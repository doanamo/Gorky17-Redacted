//! The AI upscaler (the settings `ai-upscaler` and those after it): the game's pictures made finer by a model. The locations'
//! maps and their animated scenery, objects' and units' textures, items' icons and portraits, each kind with a switch of
//! its own. There are three models to choose from (network.rs). Their networks are run here, without a library: on the GPU
//! (gpu.rs, layers.metal) or on the processor's cores (cpu.rs). Both multiply by the same forms of the weights (weights.rs)
//! and give the same picture but for rounding.
//!
//! **Nothing waits for it.** What is drawn first shows its usual upscale (MetalFX's) and asks for the finer
//! picture (finer.rs). That is made in the background, in the time the game's frames leave free (queue.rs, headroom.rs), in
//! overlapping tiles (tiles.rs), and kept in `Saves/Cache/` (cache.rs), so each model makes it only once. When
//! it is there, whoever asked mixes it in over two seconds. Only a loading screen may stay a little longer, so that the
//! location's pictures are there from the start (`ai-upscaler-loading-wait`, ahead.rs).
//!
//! **Ahead of time:** the game makes what comes soon from its launch on (from_launch.rs, soon.rs, routes.rs), the launcher every
//! picture there is (every_picture.rs).

pub mod ahead;
mod cache;
mod cpu;
pub mod every_picture;
#[allow(unsafe_code)] // Metal
pub mod finer;
mod fourier;
pub mod from_launch;
#[allow(unsafe_code)] // Metal
mod gpu;
#[allow(unsafe_code)] // Metal's events
pub mod headroom;
pub mod history;
#[allow(unsafe_code)] // the processor's vector instructions
mod lanes;
mod network;
mod originals;
#[allow(unsafe_code)] // Metal
mod partly;
mod queue;
mod routes;
pub mod soon;
pub mod tiles;
mod weights;

pub use network::Model;
pub use partly::SQUARE;
pub use queue::{loading_begins, loading_ends, new_location};
pub use settings::upscaler::Kind;
use std::path::PathBuf;
use std::sync::OnceLock;
use weights::SCALE;

/// What runs the model. Both: the GPU, and the CPU too while the GPU has little time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum On {
    Gpu,
    Processor,
    Both,
}

pub struct Settings {
    pub model: Model,
    /// The folder of the models' files.
    pub models: PathBuf,
    pub on: On,
    /// The GPU calculates in full precision instead of half.
    pub full: bool,
    /// The kinds of pictures made finer.
    pub kinds: Vec<Kind>,
    /// Missing pictures are made while the game is played, not only on loading screens and by the launcher.
    pub while_playing: bool,
    /// The most frames a second until all pictures of the game are made (soon.rs). None: the game's own rate, and only those needed soon.
    pub frame_rate: Option<u32>,
    /// The most a loading screen waits for the location's pictures.
    pub loading_wait: std::time::Duration,
    /// Where the pictures are kept.
    pub cache: PathBuf,
    /// A line a second.
    pub log: bool,
}

impl Settings {
    fn file(&self) -> PathBuf {
        self.models.join(self.model.known().file)
    }

    fn way(&self) -> settings::upscaler::Way<'static> {
        let runs_on = match self.on {
            On::Gpu => "gpu",
            On::Processor => "cpu",
            On::Both => "both",
        };
        settings::upscaler::Way { model: self.model.known().name, precision: if self.full { "full" } else { "half" }, runs_on }
    }

    /// Where the picture `stem` is kept.
    fn kept(&self, kind: Kind, stem: &str) -> PathBuf {
        let way = self.way();
        settings::upscaler::file(&self.cache, kind, stem, way.model, way.precision)
    }
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();

/// At the start, with a model.
pub fn set_up(settings: Settings) {
    let _ = SETTINGS.set(settings);
}

/// A video starts or ends: while it plays there is much time for the model, for whatever waits.
pub fn video(plays: bool) {
    if plays {
        queue::loading_ends();
    }
    headroom::set_video(plays);
}

/// The program is about to end.
pub fn game_ends() {
    queue::leave_last();
}

/// Whether pictures of this kind are made finer.
pub fn on(kind: Kind) -> bool {
    settings().is_some_and(|s| s.kinds.contains(&kind))
}

fn settings() -> Option<&'static Settings> {
    SETTINGS.get()
}

/// Whether the model's file is there and right, told once, with a warning if not.
fn model_is_there() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    *THERE.get_or_init(|| settings().is_some_and(|s| network(s).is_some()))
}

/// The model's network. None, with a warning, if its file isn't there or isn't the model's.
fn network(settings: &Settings) -> Option<network::Network> {
    let file = settings.file();
    let bytes = std::fs::read(&file).map_err(|e| warn(format!("{}: {e} (Source/Build.sh downloads the models)", file.display()))).ok()?;
    let network = settings.model.read(&bytes);
    if network.is_none() {
        warn(format!("{} is not the model {}", file.display(), settings.model.known().name));
    }
    network
}

/// The location's map `name` (`size`, 0xAARRGGBB) as kept, `SCALE` times as large each way: read at once, while the
/// location loads, so that it is there from its first frame. In bands: whole, it is hundreds of megabytes.
pub fn kept_map(name: &str, size: (usize, usize), values: &[u32]) -> Option<finer::Texture> {
    if !on(Kind::Backgrounds) {
        return None;
    }
    let started = std::time::Instant::now();
    let file = settings()?.kept(Kind::Backgrounds, &cache::stem(name, size, cache::key(values)));
    let bytes = std::fs::read(&file).ok()?;
    let uploader = finer::Uploader::new()?;
    let upload = uploader.begin(fine(size), false)?;
    if cache::bands(&bytes, fine(size), |y, rows| upload.rows(y, rows)).is_none() {
        // Out of the way, or it would be taken for done.
        warn(format!("{} is damaged: made again", file.display()));
        let _ = std::fs::remove_file(&file);
        history::damaged(&file);
        return None;
    }
    eprintln!("gorky17: finer map {name} read in {:.2} s", started.elapsed().as_secs_f64());
    Some(upload.texture())
}

/// The size of a picture `w` × `h` made larger.
fn fine((w, h): (usize, usize)) -> (usize, usize) {
    (w * SCALE, h * SCALE)
}

/// A line for `--log-ai-upscaler`.
pub fn log(line: impl FnOnce() -> String) {
    if settings().is_some_and(|s| s.log) {
        eprintln!("gorky17: finer pictures: {}", line());
    }
}

fn warn(e: String) {
    eprintln!("gorky17: warning: finer pictures: {e}");
}
