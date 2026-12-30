//! The game's pictures made finer by a model (`--upscale-model NAME`, a study): the locations' maps and their
//! animated scenery, objects' and units' textures, items' icons and portraits. There are three models to choose
//! from (network.rs). Their networks are run here, without a library: on the GPU (gpu.rs, layers.metal) or
//! on the processor's cores (cpu.rs), as `--upscale-model-on` says. Both multiply by the same forms of
//! the weights (weights.rs) and give the same picture but for rounding.
//!
//! **Nothing waits for it.** What is drawn first shows its usual upscale (MetalFX's) and asks for the finer
//! picture (finer.rs). That is made in the background, in the time the game's frames leave free (queue.rs, headroom.rs), in
//! overlapping tiles (tiles.rs), and kept in `Saves/Cache/` (cache.rs), so each model makes it only once. When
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
mod network;
mod queue;
pub mod tiles;
mod weights;

pub use network::Model;
pub use queue::new_location;
use finer::Kind;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use weights::SCALE;

/// What runs the model. Both: the GPU, and the CPU too while the GPU has little time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum On {
    Gpu,
    Processor,
    Both,
}

struct Settings {
    model: Model,
    file: PathBuf,
    on: On,
    kept: PathBuf,
    log: bool,
}

impl Settings {
    /// The folder the model's pictures of this kind are kept in: each model has its own.
    fn kept_in(&self, kind: Kind) -> PathBuf {
        self.kept.join(format!("{:?}", self.model)).join(format!("{kind:?}"))
    }
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();

/// At the start: the model, the folder the models' files are in, what runs it, the folder its pictures are kept in, and
/// whether to log a line a second.
pub fn set_up(model: Model, files: &Path, on: On, kept: &Path, log: bool) {
    let _ = SETTINGS.set(Settings { model, file: files.join(model.file()), on, kept: kept.into(), log });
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
    let Settings { model, file, .. } = settings()?;
    *KEY.get_or_init(|| {
        let bytes = std::fs::read(file).map_err(|e| warn(format!("{}: {e} (Source/Build.sh downloads the models)", file.display()))).ok()?;
        if model.read(&bytes).is_none() {
            warn(format!("{} is not the model {}", file.display(), model.name()));
            return None;
        }
        Some(cache::model_key(&bytes))
    })
}

/// The location's map `name` (`size`, 0xAARRGGBB) as kept, `SCALE` times as large each way: read at once, while the
/// location loads, so that it is there from its first frame. In bands: whole, it is hundreds of megabytes.
pub fn kept_map(name: &str, size: (usize, usize), values: &[u32]) -> Option<finer::Texture> {
    let started = std::time::Instant::now();
    let file = cache::file(&settings()?.kept_in(Kind::Scenery), name, size, cache::key(model_key()?, values));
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
