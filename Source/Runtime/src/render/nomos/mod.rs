//! The game's pictures made finer by a model (`--upscale-model FILE`, a study): the locations' maps and their
//! animated scenery, objects' and units' textures, items' icons and portraits. The model is
//! 4xNomosWebPhoto_RealPLKSR (Philip Hofmann, CC-BY-4.0), from the author's safetensors file, which holds
//! only names and numbers. Its network is run here, without a library: on the GPU (gpu.rs, nomos.metal) or
//! on the processor's cores (cpu.rs), as `--upscale-model-on` says. Both multiply by the same forms of
//! the weights (weights.rs) and give the same picture but for rounding.
//!
//! **Nothing waits for it.** What is drawn first shows its usual upscale (MetalFX's) and asks for the finer
//! picture (finer.rs). That is made in the background, in the time the game's frames leave free (queue.rs, headroom.rs), in
//! overlapping tiles (tiles.rs), and kept in `Saves/Cache/` (cache.rs), so it is made only once. When
//! it is there, whoever asked mixes it in over two seconds.

mod cache;
mod cpu;
#[allow(unsafe_code)] // Metal
pub mod finer;
mod fourier;
#[allow(unsafe_code)] // Metal
mod gpu;
#[allow(unsafe_code)] // Metal's events
pub mod headroom;
#[allow(unsafe_code)] // the processor's vector instructions
mod lanes;
mod queue;
pub mod tiles;
mod weights;

pub use queue::new_location;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use weights::{SCALE, Weights};

/// What runs the model. Both: the GPU, and the CPU too while the GPU has little time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum On {
    Gpu,
    Processor,
    Both,
}

struct Settings {
    model: PathBuf,
    on: On,
    kept: PathBuf,
    log: bool,
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();

/// At the start: the model's file, what runs it, the folder its pictures are kept in, and whether to log a line a second.
pub fn set_up(model: &Path, on: On, kept: &Path, log: bool) {
    let _ = SETTINGS.set(Settings { model: model.into(), on, kept: kept.into(), log });
}

/// Whether there is a model.
pub fn on() -> bool {
    SETTINGS.get().is_some()
}

fn settings() -> Option<&'static Settings> {
    SETTINGS.get()
}

/// What the kept pictures' names take from the model's file, read once. None, with a warning, if it isn't the model's.
fn model_key() -> Option<u64> {
    static KEY: OnceLock<Option<u64>> = OnceLock::new();
    let file = &settings()?.model;
    *KEY.get_or_init(|| {
        let bytes = std::fs::read(file).map_err(|e| warn(format!("{}: {e}", file.display()))).ok()?;
        if Weights::read(&bytes).is_none() {
            warn(format!("{} is not 4xNomosWebPhoto_RealPLKSR", file.display()));
            return None;
        }
        Some(cache::model_key(&bytes))
    })
}

/// The location's map `name` (`size`, 0xAARRGGBB) as kept, `SCALE` times as large each way: read at once, while the
/// location loads, so that it is there from its first frame. In bands: whole, it is hundreds of megabytes.
pub fn kept_map(name: &str, size: (usize, usize), values: &[u32]) -> Option<finer::Texture> {
    let started = std::time::Instant::now();
    let file = cache::file(&settings()?.kept.join("Scenery"), name, size, cache::key(model_key()?, values));
    let bytes = std::fs::read(&file).ok()?;
    let uploader = finer::Uploader::new()?;
    let upload = uploader.begin(fine(size), false)?;
    if cache::bands(&bytes, fine(size), |y, rows| upload.rows(y, rows)).is_none() {
        warn(format!("{} is damaged: made again", file.display()));
        return None;
    }
    eprintln!("gorky17: finer map {name} read in {:.2} s", started.elapsed().as_secs_f64());
    Some(upload.texture())
}

/// The size of a picture `w` × `h` made larger.
fn fine((w, h): (usize, usize)) -> (usize, usize) {
    (w * SCALE, h * SCALE)
}

/// A line for `--log-upscale-model`.
pub fn log(line: impl FnOnce() -> String) {
    if settings().is_some_and(|s| s.log) {
        eprintln!("gorky17: finer pictures: {}", line());
    }
}

fn warn(e: String) {
    eprintln!("gorky17: warning: finer pictures: {e}");
}
