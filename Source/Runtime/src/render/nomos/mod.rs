//! A location's scenery upscaled by a model when it loads (`--scenery-model FILE`, a study):
//! 4xNomosWebPhoto_RealPLKSR (Philip Hofmann, CC-BY-4.0), from the author's safetensors file, which holds
//! only names and numbers. Its network is run here, without a library: on the GPU (gpu.rs, nomos.metal) or,
//! with `--scenery-model-on cpu`, on the processor's cores (cpu.rs). Both multiply by the same forms of
//! the weights (weights.rs) and give the same picture but for rounding.
//!
//! The map is upscaled in tiles, as the network's group normalization works on a whole picture: each
//! tile overlaps its neighbours by twice `EDGE`, faded over the middle half. Loading waits for it,
//! once: the picture is then kept in `Saves/Cache/Scenery/` (cache.rs).

mod cache;
mod cpu;
mod fourier;
#[allow(unsafe_code)] // Metal
mod gpu;
#[allow(unsafe_code)] // the processor's vector instructions
mod lanes;
mod weights;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::MTLDevice;
use std::path::Path;
use weights::{SCALE, Weights};

type Device = Retained<ProtocolObject<dyn MTLDevice>>;

/// A tile's side and its margin to each side, in map pixels.
const TILE: usize = 512;
const EDGE: usize = 32;

enum Engine {
    Cpu(cpu::Cpu),
    Gpu(Box<gpu::Gpu>),
}

/// The map `name` (`w` × `h`, 0xAARRGGBB) `SCALE` times as large each way: as kept in the folder `kept`, or
/// made by the model in `file` and kept there. None, with a warning, if the file isn't the model's or the
/// GPU fails.
pub fn picture(name: &str, kept: &Path, file: &Path, on_cpu: bool, device: &Device, size: (usize, usize), values: &[u32]) -> Option<Vec<u32>> {
    let started = std::time::Instant::now();
    let bytes = std::fs::read(file).map_err(|e| warn(format!("{}: {e}", file.display()))).ok()?;
    let (w, h) = size;
    let kept = kept.join(format!("{name}-{w}x{h}-{:016x}.g17p", cache::key(&bytes, values)));
    if let Some(picture) = cache::read(&kept, (w * SCALE, h * SCALE)) {
        eprintln!("gorky17: scenery model: {} loaded in {:.2} s", kept.display(), started.elapsed().as_secs_f64());
        return Some(picture);
    }
    let Some(weights) = Weights::read(&bytes) else {
        warn(format!("{} is not 4xNomosWebPhoto_RealPLKSR", file.display()));
        return None;
    };
    let picture = upscale(&weights, on_cpu, device, size, values)?;
    match cache::write(&kept, w * SCALE, &picture) {
        Ok(()) => eprintln!("gorky17: scenery model: kept as {}", kept.display()),
        Err(e) => warn(format!("{}: {e}", kept.display())),
    }
    Some(picture)
}

fn warn(e: String) {
    eprintln!("gorky17: warning: scenery model: {e}");
}

/// The map upscaled, on the processor (`on_cpu`) or on `device`.
fn upscale(weights: &Weights, on_cpu: bool, device: &Device, (w, h): (usize, usize), values: &[u32]) -> Option<Vec<u32>> {
    let started = std::time::Instant::now();
    let mut engine = if on_cpu { Engine::Cpu(cpu::Cpu::new(weights)) } else { Engine::Gpu(Box::new(gpu::Gpu::new(device, weights).map_err(warn).ok()?)) };
    let ready = started.elapsed().as_secs_f64();
    let (tiles_x, tiles_y) = (tiles(w), tiles(h));
    let (fine_w, fine_h) = (w * SCALE, h * SCALE);
    // The tiles' weighted sum, in 256ths, by channel.
    let mut sum = vec![[0u16; 3]; fine_w * fine_h];
    for (iy, &y0) in tiles_y.iter().enumerate() {
        for (ix, &x0) in tiles_x.iter().enumerate() {
            let picture: Vec<u32> = (0..TILE * TILE).map(|i| values[mirror(y0 + (i / TILE) as isize, h) * w + mirror(x0 + (i % TILE) as isize, w)]).collect();
            let fine = match &mut engine {
                Engine::Cpu(cpu) => cpu.run(&picture, TILE),
                Engine::Gpu(gpu) => gpu.run(&picture, TILE).map_err(warn).ok()?,
            };
            let (across, down) = (weights_along(ix, tiles_x.len()), weights_along(iy, tiles_y.len()));
            for (i, (row, wy)) in fine.chunks_exact(TILE * SCALE).zip(&down).enumerate() {
                let y = y0 * SCALE as isize + i as isize;
                if *wy == 0.0 || y < 0 || y >= fine_h as isize {
                    continue;
                }
                let out = &mut sum[y as usize * fine_w..][..fine_w];
                for (i, (v, wx)) in row.iter().zip(&across).enumerate() {
                    let x = x0 * SCALE as isize + i as isize;
                    if *wx == 0.0 || x < 0 || x >= fine_w as isize {
                        continue;
                    }
                    let o = &mut out[x as usize];
                    for (o, shift) in o.iter_mut().zip([16, 8, 0]) {
                        *o = o.saturating_add(((v >> shift & 0xff) as f32 * wx * wy * 256.0).round() as u16);
                    }
                }
            }
        }
    }
    let count = tiles_x.len() * tiles_y.len();
    let place = if on_cpu { "CPU" } else { "GPU" };
    eprintln!("gorky17: scenery model on the {place}: {w}x{h} in {count} tiles, {:.1} s ({ready:.1} s to get ready)", started.elapsed().as_secs_f64());
    let eight = |v: u16| (v as u32 + 128 >> 8).min(255);
    Some(sum.into_iter().map(|[r, g, b]| 0xff00_0000 | eight(r) << 16 | eight(g) << 8 | eight(b)).collect())
}

/// Where the tiles over `length` map pixels start.
fn tiles(length: usize) -> Vec<isize> {
    (-(EDGE as isize)..length as isize - EDGE as isize).step_by(TILE - 2 * EDGE).collect()
}

/// The map pixel `i`, mirrored at the map's sides.
fn mirror(mut i: isize, length: usize) -> usize {
    let n = length as isize;
    while i < 0 || i >= n {
        i = if i < 0 { -i - 1 } else { 2 * n - 1 - i };
    }
    i as usize
}

/// How much tile `i` of `count` along a side counts at each of its fine pixels: faded to nothing toward
/// a neighbour, whose weight there makes it up to 1.
fn weights_along(i: usize, count: usize) -> Vec<f32> {
    let side = TILE * SCALE;
    let fade = (EDGE * SCALE) as f32;
    let ramp = |d: usize| ((d as f32 + 0.5 - fade / 2.0) / fade).clamp(0.0, 1.0);
    (0..side).map(|f| (if i > 0 { ramp(f) } else { 1.0 }) * (if i + 1 < count { ramp(side - 1 - f) } else { 1.0 })).collect()
}
