//! The locations' scenery upscaled by a model (`--scenery-model FILE`, a study):
//! 4xNomosWebPhoto_RealPLKSR (Philip Hofmann, CC-BY-4.0), from the author's safetensors file, which holds
//! only names and numbers. Its network is run here, without a library: on the GPU (gpu.rs, nomos.metal) or
//! on the processor's cores (cpu.rs), as `--scenery-model-on` says. Both multiply by the same forms of
//! the weights (weights.rs) and give the same picture but for rounding.
//!
//! A map is upscaled in overlapping tiles (tiles.rs), once: the picture is then kept in
//! `Saves/Cache/Scenery/` (cache.rs). Either loading the location waits for it (`picture`), or a queue
//! makes it in the background, in the time the game's frames leave free (queue.rs, headroom.rs).

mod cache;
mod cpu;
mod fourier;
#[allow(unsafe_code)] // Metal
mod gpu;
#[allow(unsafe_code)] // Metal's events
pub mod headroom;
#[allow(unsafe_code)] // the processor's vector instructions
mod lanes;
pub mod queue;
mod tiles;
mod weights;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::MTLDevice;
use std::path::Path;
use tiles::{Assembly, TILE, Tiles};
use weights::{SCALE, Weights};

type Device = Retained<ProtocolObject<dyn MTLDevice>>;

/// What runs the model. Both: the GPU, and in the queue the CPU too while the GPU has little time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum On {
    Gpu,
    Cpu,
    Both,
}

/// The threads the CPU's work is shared by.
#[derive(Clone, Copy)]
enum Crew {
    /// Every core: the game waits.
    All,
    /// The cores the game leaves free, at a lower priority than its threads.
    Spare,
}

impl Crew {
    /// How many there may be now.
    fn threads(self) -> usize {
        match self {
            Crew::All => std::thread::available_parallelism().map_or(4, |n| n.get()),
            Crew::Spare => headroom::cores(),
        }
    }

    /// The same, once there is at least one.
    fn wait(self) -> usize {
        match self {
            Crew::All => self.threads(),
            Crew::Spare => headroom::wait_for_cores(),
        }
    }

    /// The calling thread joins.
    fn join(self) {
        if let Crew::Spare = self {
            crate::render::text_edges::utility_priority();
        }
    }
}

enum Engine {
    Cpu(cpu::Cpu),
    Gpu(Box<gpu::Gpu>),
}

/// The map `name` (`w` × `h`, 0xAARRGGBB) `SCALE` times as large each way: as kept in the folder `kept`, or,
/// with `make`, made by the model in `file` and kept there. None, with a warning, if the file isn't the
/// model's or the GPU fails.
pub fn picture(name: &str, kept: &Path, file: &Path, make: Option<On>, device: &Device, size: (usize, usize), values: &[u32]) -> Option<Vec<u32>> {
    let started = std::time::Instant::now();
    let bytes = std::fs::read(file).map_err(|e| warn(format!("{}: {e}", file.display()))).ok()?;
    let (w, h) = size;
    let kept = cache::file(kept, name, size, cache::key(cache::model_key(&bytes), values));
    if let Some(picture) = cache::read(&kept, (w * SCALE, h * SCALE)) {
        eprintln!("gorky17: scenery model: {} loaded in {:.2} s", kept.display(), started.elapsed().as_secs_f64());
        return Some(picture);
    }
    let on = make?;
    let weights = Weights::read(&bytes).or_else(|| wrong_file(file))?;
    let picture = upscale(&weights, on, device, size, values)?;
    match cache::write(&kept, &cache::pack(w * SCALE, &picture)) {
        Ok(()) => eprintln!("gorky17: scenery model: kept as {}", kept.display()),
        Err(e) => warn(format!("{}: {e}", kept.display())),
    }
    Some(picture)
}

fn wrong_file<T>(file: &Path) -> Option<T> {
    warn(format!("{} is not 4xNomosWebPhoto_RealPLKSR", file.display()));
    None
}

fn warn(e: String) {
    eprintln!("gorky17: warning: scenery model: {e}");
}

/// The map upscaled while the game waits.
fn upscale(weights: &Weights, on: On, device: &Device, (w, h): (usize, usize), values: &[u32]) -> Option<Vec<u32>> {
    let started = std::time::Instant::now();
    let mut engine = match on {
        On::Cpu => Engine::Cpu(cpu::Cpu::new(weights, Crew::All)),
        On::Gpu | On::Both => Engine::Gpu(Box::new(gpu::Gpu::new(device, weights, Crew::All).map_err(warn).ok()?)),
    };
    let ready = started.elapsed().as_secs_f64();
    let tiles = Tiles::new((w, h));
    let mut assembly = Assembly::new(&tiles);
    let mut picture = vec![0u32; w * h * SCALE * SCALE];
    for i in 0..tiles.count() {
        let tile = tiles.cut(values, i);
        let fine = match &mut engine {
            Engine::Cpu(cpu) => cpu.run(&tile, TILE),
            Engine::Gpu(gpu) => gpu.run(&tile, TILE).map_err(warn).ok()?,
        };
        assembly.add(&tiles, i, &fine, |s, strip| picture[s * tiles::ROWS * w * SCALE..][..strip.len()].copy_from_slice(&strip));
    }
    let place = if on == On::Cpu { "CPU" } else { "GPU" };
    eprintln!("gorky17: scenery model on the {place}: {w}x{h} in {} tiles, {:.1} s ({ready:.1} s to get ready)", tiles.count(), started.elapsed().as_secs_f64());
    Some(picture)
}
