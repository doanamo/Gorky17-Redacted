//! `--dump-textures FOLDER` (a study; changes nothing): what the Direct3D path's textures
//! (the models' skins and everything else drawn with a texture) would look like upscaled by
//! MetalFX, before that is built into the renderer (`TODO.md`, "run character and object
//! textures through MetalFX").
//!
//! The first time a texture surface is drawn with a content not seen before (at most
//! `PER_SURFACE` contents per surface: the shadow changes every frame), it is saved as
//! `tex_NNN_orig.bmp` (its own size) and `tex_NNN_sheet.bmp`: four panels at 4 times its size,
//! side by side: nearest (the texels), bilinear (what the GPU does today when it magnifies),
//! MetalFX 2x (shown nearest 2x) and MetalFX 4x. A texture with alpha is shown over a mid grey
//! (straight alpha, as the game blends), and a second row shows the alpha itself (white =
//! opaque); MetalFX's alpha is its output as it comes. Every new content of every surface gets a
//! line `gorky17: texture-dump: …` with its size, channel masks, the sampler states of the draw
//! (D3DFILTER mag/min: 1 nearest, 2 linear; D3DTADDRESS u/v: 1 wrap, 2 mirror, 3 clamp) and
//! whether it was saved; `Tools/Analysis/Scripts/SummariseTextures.py` sums them up. Every new
//! blending of a surface gets a `gorky17: texture-blend: …` line (ALPHABLENDENABLE, SRCBLEND,
//! DESTBLEND, TEXTUREMAPBLEND).
//!
//! It also measures how much each texture is magnified on screen: for every textured triangle
//! (lists, strips, fans), its area in twin pixels (640×480 times the twin's scale) against its
//! area in texels. Every 300 flips a line `gorky17: texture-cover: …` per surface gives the
//! overall linear magnification (twin pixels per texel, square root of the area ratio) and the
//! share of its screen area drawn magnified more than 1, 2 and 4 times. Above 1 the GPU
//! stretches the texture (an upscaled one would show more detail there); below 1 it shrinks it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::ptr::NonNull;

use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLCommandBuffer, MTLCommandQueue, MTLDevice, MTLOrigin, MTLRegion, MTLSize, MTLTexture};

use crate::direct3d::Upscaler;

/// Contents saved per surface at most.
const PER_SURFACE: usize = 2;
/// The sheet's scale.
const SCALE: usize = 4;
/// The grey a texture with alpha is shown over.
const GREY: f32 = 128.0;

pub struct TextureDump {
    folder: PathBuf,
    /// Contents seen (surface, hash of its texels).
    seen: HashSet<(u32, u64)>,
    /// Contents seen per surface.
    per_surface: HashMap<u32, usize>,
    saved: usize,
    /// Blend states seen per surface (a `texture-blend:` line at each new one).
    blends: HashSet<(u32, [u32; 4])>,
    /// Per surface: texture size, screen area (twin pixels), texel area, screen area magnified
    /// more than 1, 2 and 4 times.
    cover: HashMap<u32, Cover>,
    flips: u64,
}

#[derive(Default)]
struct Cover {
    size: (usize, usize),
    screen: f64,
    texels: f64,
    over: [f64; 3],
}

/// What a draw tells about its texture.
pub struct Sampling {
    pub mag: u32,
    pub min: u32,
    pub u: u32,
    pub v: u32,
    /// ALPHABLENDENABLE, SRCBLEND, DESTBLEND (D3DBLEND: 1 zero, 2 one, 3 srccolor,
    /// 5 srcalpha, 6 invsrcalpha, 9 destcolor ...) and TEXTUREMAPBLEND (D3DTEXTUREBLEND).
    pub blend: [u32; 4],
}

impl TextureDump {
    pub fn new(folder: PathBuf) -> TextureDump {
        if let Err(e) = std::fs::create_dir_all(&folder) {
            eprintln!("gorky17: texture-dump: can't make {}: {e}", folder.display());
        }
        TextureDump { folder, seen: HashSet::new(), per_surface: HashMap::new(), saved: 0, blends: HashSet::new(), cover: HashMap::new(), flips: 0 }
    }

    /// A draw with `texture` (BGRA 8 in shared memory, as uploaded) of surface `surface`.
    pub fn drawn(&mut self, device: &ProtocolObject<dyn MTLDevice>, queue: &ProtocolObject<dyn MTLCommandQueue>, surface: u32, texture: &ProtocolObject<dyn MTLTexture>, masks: [u32; 4], sampling: Sampling) {
        let (w, h) = (texture.width(), texture.height());
        if self.blends.insert((surface, sampling.blend)) {
            let b = sampling.blend;
            eprintln!("gorky17: texture-blend: surface {surface:#x} {w}x{h} alphablend {} src {} dest {} texturemapblend {}", b[0], b[1], b[2], b[3]);
        }
        let texels = read(texture);
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut s = std::collections::hash_map::DefaultHasher::new();
            texels.hash(&mut s);
            s.finish()
        };
        if !self.seen.insert((surface, hash)) {
            return;
        }
        let count = {
            let c = self.per_surface.entry(surface).or_insert(0);
            *c += 1;
            *c
        };
        let save = count <= PER_SURFACE;
        let alpha = masks[3] != 0;
        let name = format!("tex_{:03}", self.saved);
        let opaque_share = texels.chunks_exact(4).filter(|p| p[3] == 255).count() as f32 / (w * h) as f32;
        let mut note = String::new();
        if save {
            self.saved += 1;
            note = match self.save(device, queue, &name, &texels, (w, h), alpha) {
                Ok(()) => format!(" saved {name}"),
                Err(e) => format!(" saved {name} without MetalFX: {e}"),
            };
        }
        eprintln!(
            "gorky17: texture-dump: surface {surface:#x} {w}x{h} masks {:#x} {:#x} {:#x} {:#x} alpha {} opaque {:.3} mag {} min {} u {} v {} content {}{note}",
            masks[0], masks[1], masks[2], masks[3], if alpha { "yes" } else { "no" }, opaque_share, sampling.mag, sampling.min, sampling.u, sampling.v, count
        );
    }

    /// The triangles of a textured draw: `corners` holds each triangle's three (x, y, u, v), x
    /// and y in game pixels; `scale` is twin pixels per game pixel.
    pub fn covered(&mut self, surface: u32, size: (usize, usize), scale: f32, corners: &[[(f32, f32, f32, f32); 3]]) {
        let c = self.cover.entry(surface).or_default();
        c.size = size;
        let area = |p: [(f64, f64); 3]| ((p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1)).abs() / 2.0;
        let s = scale as f64;
        for t in corners {
            let screen = area(t.map(|v| (v.0 as f64 * s, v.1 as f64 * s)));
            let texels = area(t.map(|v| (v.2 as f64 * size.0 as f64, v.3 as f64 * size.1 as f64)));
            if screen <= 0.0 || texels <= 0.0 {
                continue;
            }
            c.screen += screen;
            c.texels += texels;
            let magnified = (screen / texels).sqrt();
            for (i, limit) in [1.0, 2.0, 4.0].iter().enumerate() {
                if magnified > *limit {
                    c.over[i] += screen;
                }
            }
        }
    }

    /// A flip: every 300th prints the magnification per surface (largest screen area first).
    pub fn flipped(&mut self) {
        self.flips += 1;
        if self.flips % 300 != 0 {
            return;
        }
        let mut all: Vec<_> = self.cover.iter().collect();
        all.sort_by(|a, b| b.1.screen.total_cmp(&a.1.screen));
        for (surface, c) in all {
            eprintln!(
                "gorky17: texture-cover: flip {} surface {surface:#x} {}x{} screen {:.0} magnification {:.2} over1 {:.2} over2 {:.2} over4 {:.2}",
                self.flips, c.size.0, c.size.1, c.screen, (c.screen / c.texels).sqrt(), c.over[0] / c.screen, c.over[1] / c.screen, c.over[2] / c.screen
            );
        }
    }

    fn save(&self, device: &ProtocolObject<dyn MTLDevice>, queue: &ProtocolObject<dyn MTLCommandQueue>, name: &str, texels: &[u8], (w, h): (usize, usize), alpha: bool) -> Result<(), String> {
        let bmp = |file: String, bgra: &[u8], width: usize, height: usize| {
            let path = self.folder.join(file);
            if let Err(e) = crate::display::save_bmp_bgra(&path, bgra, width, height) {
                eprintln!("gorky17: texture-dump: can't save {}: {e}", path.display());
            }
        };
        bmp(format!("{name}_orig.bmp"), texels, w, h);
        let (sw, sh) = (w * SCALE, h * SCALE);
        let nearest = enlarge(texels, (w, h), SCALE);
        let bilinear = bilinear(texels, (w, h), SCALE);
        let fx2 = upscale(device, queue, texels, (w, h), 2);
        let fx4 = upscale(device, queue, texels, (w, h), SCALE);
        let error = fx2.as_ref().err().or(fx4.as_ref().err()).cloned();
        let blank = vec![0u8; sw * sh * 4];
        let fx2 = fx2.map(|p| enlarge(&p, (w * 2, h * 2), SCALE / 2)).unwrap_or_else(|_| blank.clone());
        let fx4 = fx4.unwrap_or_else(|_| blank.clone());
        let panels = [&nearest, &bilinear, &fx2, &fx4];
        // Sheet: panels with an 8-pixel gap; a second row of alpha for textures with alpha.
        const GAP: usize = 8;
        let rows = if alpha { 2 } else { 1 };
        let (tw, th) = (panels.len() * sw + (panels.len() - 1) * GAP, rows * sh + (rows - 1) * GAP);
        let mut sheet = vec![0u8; tw * th * 4];
        for (i, panel) in panels.iter().enumerate() {
            for y in 0..sh {
                for x in 0..sw {
                    let p = &panel[(y * sw + x) * 4..(y * sw + x) * 4 + 4];
                    let o = (y * tw + i * (sw + GAP) + x) * 4;
                    if alpha {
                        let a = p[3] as f32 / 255.0;
                        for c in 0..3 {
                            sheet[o + c] = (p[c] as f32 * a + GREY * (1.0 - a)).round() as u8;
                        }
                        let o2 = ((y + sh + GAP) * tw + i * (sw + GAP) + x) * 4;
                        sheet[o2..o2 + 3].fill(p[3]);
                    } else {
                        sheet[o..o + 3].copy_from_slice(&p[..3]);
                    }
                }
            }
        }
        bmp(format!("{name}_sheet.bmp"), &sheet, tw, th);
        error.map_or(Ok(()), Err)
    }
}

/// A shared texture's BGRA 8 texels.
fn read(texture: &ProtocolObject<dyn MTLTexture>) -> Vec<u8> {
    let (w, h) = (texture.width(), texture.height());
    let mut bgra = vec![0u8; w * h * 4];
    let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
    // SAFETY: a shared texture filled by the CPU (direct3d.rs `replace_rect`); rows of w*4 bytes.
    unsafe { texture.getBytes_bytesPerRow_fromRegion_mipmapLevel(NonNull::new(bgra.as_mut_ptr().cast()).unwrap(), w * 4, region, 0) };
    bgra
}

/// Nearest: every texel `scale` × `scale` times.
fn enlarge(bgra: &[u8], (w, h): (usize, usize), scale: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * scale * scale * 4];
    for y in 0..h * scale {
        for x in 0..w * scale {
            let i = ((y / scale) * w + x / scale) * 4;
            let o = (y * w * scale + x) * 4;
            out[o..o + 4].copy_from_slice(&bgra[i..i + 4]);
        }
    }
    out
}

/// Bilinear as the GPU samples a magnified texture (texel centres at half coordinates; the
/// edges clamped).
fn bilinear(bgra: &[u8], (w, h): (usize, usize), scale: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * scale * scale * 4];
    let at = |x: isize, y: isize, c: usize| bgra[((y.clamp(0, h as isize - 1) as usize) * w + x.clamp(0, w as isize - 1) as usize) * 4 + c] as f32;
    for y in 0..h * scale {
        let fy = (y as f32 + 0.5) / scale as f32 - 0.5;
        let (y0, ty) = (fy.floor() as isize, fy - fy.floor());
        for x in 0..w * scale {
            let fx = (x as f32 + 0.5) / scale as f32 - 0.5;
            let (x0, tx) = (fx.floor() as isize, fx - fx.floor());
            let o = (y * w * scale + x) * 4;
            for c in 0..4 {
                let top = at(x0, y0, c) * (1.0 - tx) + at(x0 + 1, y0, c) * tx;
                let bottom = at(x0, y0 + 1, c) * (1.0 - tx) + at(x0 + 1, y0 + 1, c) * tx;
                out[o + c] = (top * (1.0 - ty) + bottom * ty).round() as u8;
            }
        }
    }
    out
}

/// MetalFX's spatial scaler, `scale` times, waited for.
fn upscale(device: &ProtocolObject<dyn MTLDevice>, queue: &ProtocolObject<dyn MTLCommandQueue>, bgra: &[u8], (w, h): (usize, usize), scale: usize) -> Result<Vec<u8>, String> {
    let scaler = Upscaler::new(device, (w as u32, h as u32), ((w * scale) as u32, (h * scale) as u32))?;
    let input = crate::direct3d::shared_texture(device, w, h, scaler.input_usage)?;
    let output = crate::direct3d::shared_texture(device, w * scale, h * scale, scaler.output_usage)?;
    let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
    // SAFETY: `bgra` holds w*h texels, rows of w*4 bytes.
    unsafe { input.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, NonNull::new(bgra.as_ptr() as *mut _).unwrap(), w * 4) };
    let commands = queue.commandBuffer().ok_or("no command buffer")?;
    scaler.encode_into(&commands, &input, &output);
    commands.commit();
    // SAFETY: waits for the command buffer just committed.
    unsafe { commands.waitUntilCompleted() };
    Ok(read(&output))
}
