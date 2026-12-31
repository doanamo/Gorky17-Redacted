//! The neural upscaler (the settings `neural-upscaler` and those after it): the game's pictures made finer by a model. The locations'
//! maps and their animated scenery, objects' and units' textures, items' icons, portraits and the interface, each
//! kind with a switch of its own. There are three models to choose from (network.rs). Their networks are run here, without a library, on the GPU
//! (gpu.rs, layers.metal). The same on the processor (cpu.rs) is the reference the GPU's pictures are checked against
//! (`tests`), in plain code: it is far slower, and only the tests have it.
//!
//! **Nothing waits for it.** What is drawn first shows its usual upscale (MetalFX's) and asks for the finer
//! picture (finer.rs). That is made in the background, in the time the game's frames leave free (queue.rs, headroom.rs), in
//! overlapping tiles (tiles.rs), and kept in `Saves/Cache/` (cache.rs), so each model makes it only once. When
//! it is there, whoever asked mixes it in over two seconds. Only a loading screen may stay a little longer, so that the
//! location's pictures are there from the start (`neural-upscaler-loading-wait`, ahead.rs).
//!
//! **Ahead of time:** the game makes what comes soon from its launch on (from_launch.rs, soon.rs, routes.rs), the launcher every
//! picture there is (every_picture.rs).

pub mod ahead;
mod cache;
#[cfg(test)]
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
mod jpeg;
#[cfg(test)]
#[allow(unsafe_code)] // the processor's vector instructions
mod lanes;
mod location_files;
mod network;
#[allow(unsafe_code)] // Metal
mod partly;
pub mod progress;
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

pub struct Settings {
    pub model: Model,
    /// The folder of the models' files.
    pub models: PathBuf,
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
    /// What is the same as something made before is taken from there (`settings::upscaler::REUSE`).
    pub reuse: bool,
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
        settings::upscaler::Way { model: self.model.known().name, precision: if self.full { "full" } else { "half" } }
    }

    /// Where the picture `stem` is kept.
    fn kept(&self, kind: Kind, stem: &str) -> PathBuf {
        let way = self.way();
        settings::upscaler::file(&self.cache, kind, stem, way.model, way.precision)
    }

    /// The same, for one to be read or made: with `reuse` a map that isn't there yet is copied from another location's that is the same.
    fn kept_or_same(&self, kind: Kind, stem: &str) -> PathBuf {
        let file = self.kept(kind, stem);
        if self.reuse && kind == Kind::Backgrounds && !file.exists()
            && let Some(same) = settings::upscaler::same(&file)
        {
            // Under another name first, as cache::write.
            let part = file.with_extension("part");
            match std::fs::copy(&same, &part).and_then(|_| std::fs::rename(&part, &file)) {
                Ok(()) => {
                    log(|| format!("{stem} is the same as {}", same.display()));
                    progress::made(kind, stem);
                }
                Err(e) => warn(format!("{}: {e}", file.display())),
            }
        }
        file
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

/// Whether the port draws pictures of this kind itself so that the model's can be shown, whatever the setting of their first pass
/// says (`upscale-textures`, `upscale-interface` and the like): that only decides what shows until the model's is there.
pub fn draws(kind: Kind) -> bool {
    on(kind) && !crate::render::original_look::drawing()
}

/// Whether pictures of this kind are made finer.
pub fn on(kind: Kind) -> bool {
    settings().is_some_and(|s| s.kinds.contains(&kind))
}

/// Whether something drawn anew shows in place of a picture that the setting `remade` (`Picture::remade`) does this for: it isn't
/// made ahead then. Where the game's own shows after all, it is asked for as it is drawn.
fn is_remade(remade: Option<&str>) -> bool {
    remade.is_some_and(|setting| crate::on(&format!("--{setting}")))
}

/// The pictures of the list that are to be made.
fn listed() -> impl Iterator<Item = &'static ::settings::upscaler::Picture> {
    let language = ::settings::release::language(&crate::game_files());
    let all = ::settings::upscaler::listed(language.as_deref(), |setting| crate::on(&format!("--{setting}")));
    all.filter(|p| on(p.kind) && !is_remade(p.remade)).collect::<Vec<_>>().into_iter()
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
    let file = settings()?.kept_or_same(Kind::Backgrounds, &cache::stem(name, size, cache::key(values)));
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

/// A line for `--log-neural-upscaler`.
pub fn log(line: impl FnOnce() -> String) {
    if settings().is_some_and(|s| s.log) {
        eprintln!("gorky17: finer pictures: {}", line());
    }
}

fn warn(e: String) {
    eprintln!("gorky17: warning: finer pictures: {e}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every model whose file is there (Source/Build.sh) makes the same of a picture on the GPU as on the CPU.
    #[test]
    fn the_gpu_makes_what_the_cpu_does() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Data/Upscalers");
        let Ok(metal) = crate::platform::mac::display::metal() else {
            return eprintln!("not checked: no GPU");
        };
        // Soft shapes, edges and noise.
        let side = 128;
        let value = |x: usize, y: usize, c: usize| {
            let soft = 90.0 + 60.0 * ((x * (c + 1)) as f32 / 23.0).sin() + 40.0 * (y as f32 / 17.0).cos();
            let edge = if (x / 9 + y / 14) % 3 == 0 { 45.0 } else { 0.0 };
            let noise = ((x * 7919 + y * 104_729 + c * 31) % 17) as f32;
            (soft + edge + noise).clamp(0.0, 255.0) as u32
        };
        let picture: Vec<u32> = (0..side * side).map(|p| (0..3).fold(0, |all, c| all << 8 | value(p % side, p / side, c))).collect();
        for known in &settings::upscaler::MODELS {
            let Ok(bytes) = std::fs::read(folder.join(known.file)) else {
                eprintln!("not checked: {} is not there", known.file);
                continue;
            };
            let network = Model::by_name(known.name).and_then(|m| m.read(&bytes)).expect(known.name);
            let expected = cpu::Engine::new(&network).run(&picture, side);
            for (full, mean, most) in [(true, 0.01, 1), (false, 0.5, 10)] {
                let mut gpu = gpu::Gpu::new(&metal.device, &network, full).unwrap();
                gpu.begin(&picture, side).unwrap();
                while !gpu.finished() {
                    gpu.advance(8.0).unwrap();
                }
                let made = gpu.result();
                assert_eq!(made.len(), expected.len());
                let off = |(a, b): (&u32, &u32)| [16, 8, 0].map(|s| (a >> s & 0xff).abs_diff(b >> s & 0xff));
                let all: Vec<u32> = made.iter().zip(&expected).flat_map(off).collect();
                let (average, worst) = (all.iter().sum::<u32>() as f64 / all.len() as f64, all.iter().max().copied().unwrap_or(0));
                eprintln!("{} {}: {average:.3} off on average, {worst} at most", known.name, if full { "full" } else { "half" });
                assert!(average <= mean && worst <= most, "{}, full precision {full}: {average} off on average, {worst} at most", known.name);
            }
        }
    }
}
