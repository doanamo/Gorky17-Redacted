//! Maps upscaled in the background while the game runs, in what its frames leave free (headroom.rs): each goes to
//! `Saves/Cache/Scenery/` (cache.rs), where loading its location finds it.
//!
//! The maps wait in a queue (`add`), the first added first. The GPU's worker, the CPU's or both take its tiles one by
//! one (with both, the CPU only while the GPU has little time: otherwise it is much the slower and slows the GPU down); a third thread puts the results together and packs them strip by strip, so that a map never lies in memory
//! whole. The workers and the engines' memory are gone once the queue is empty.
//!
//! Which maps to queue, and in what order, is not decided here: so far only `--scenery-queue` fills it.

use super::tiles::{Assembly, TILE, Tiles};
use super::weights::{SCALE, Weights};
use super::{Crew, On, cache, cpu, gpu, headroom, warn};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, mpsc};
use std::time::{Duration, Instant};

/// A map to upscale.
pub struct Map {
    pub name: String,
    pub size: (usize, usize),
    /// 0xAARRGGBB.
    pub values: Vec<u32>,
}

/// One being upscaled.
struct Making {
    map: Map,
    tiles: Tiles,
    file: PathBuf,
    started: Instant,
    /// The next tile to take.
    next: AtomicUsize,
}

/// A tile's result.
struct Done {
    making: Arc<Making>,
    tile: usize,
    on: On,
    fine: Vec<u32>,
}

struct Settings {
    model: PathBuf,
    on: On,
    kept: PathBuf,
    log: bool,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Map>,
    making: Option<Arc<Making>>,
    /// Whether a worker is looking whether the next map is kept already.
    looking: bool,
    /// The workers at a tile: as long as there is one the others stay, for the maps that come meanwhile.
    busy: usize,
    running: bool,
}

/// A tile taken, until its worker drops it.
struct Taken {
    making: Arc<Making>,
    tile: usize,
}

impl Drop for Taken {
    fn drop(&mut self) {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        state(&mut guard).busy -= 1;
        CHANGED.notify_all();
    }
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();
static STATE: Mutex<Option<State>> = Mutex::new(None);
static CHANGED: Condvar = Condvar::new();
/// The tiles done and the GPU's microseconds since the log's last line.
static TILES_DONE: AtomicU32 = AtomicU32::new(0);
static GPU_MICROSECONDS: AtomicU32 = AtomicU32::new(0);

/// Before the first `add`: the model's `file`, what runs it, the folder the pictures are kept in, and whether to log a line
/// a second.
pub fn set_up(model: &Path, on: On, kept: &Path, log: bool) {
    let _ = SETTINGS.set(Settings { model: model.into(), on, kept: kept.into(), log });
}

/// Queues `map`; one kept already is dropped when its turn comes.
pub fn add(map: Map) {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = guard.get_or_insert_default();
    s.waiting.push_back(map);
    if !s.running {
        s.running = true;
        spawn("scenery queue", run);
    }
    CHANGED.notify_all();
}

/// Queues every map `NAME-WxH.bgra` in `folder` (scenery_pictures.rs writes them), by name.
pub fn add_folder(folder: PathBuf) {
    spawn("scenery queue folder", move || {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.sort();
        for file in files {
            let Some((name, size)) = file.file_name().and_then(|n| n.to_str()?.strip_suffix(".bgra")?.rsplit_once('-')) else { continue };
            let Some((w, h)) = size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) else { continue };
            let Ok(bytes) = std::fs::read(&file) else { continue };
            if w * h * 4 == bytes.len() && w > 0 && h > 0 {
                add(Map { name: name.into(), size: (w, h), values: bytes.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect() });
            }
        }
    });
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    let started = std::thread::Builder::new().name(name.into()).spawn(|| {
        crate::render::text_edges::utility_priority();
        f();
    });
    if let Err(e) = started {
        warn(format!("no thread for the queue: {e}"));
    }
}

fn state<'a>(guard: &'a mut MutexGuard<'static, Option<State>>) -> &'a mut State {
    guard.get_or_insert_default()
}

/// Works until the queue is empty.
fn run() {
    let settings = SETTINGS.get().expect("set up before the first map");
    let model = std::fs::read(&settings.model).map_err(|e| warn(format!("{}: {e}", settings.model.display()))).ok();
    let weights = model.as_ref().and_then(|bytes| Weights::read(bytes).or_else(|| super::wrong_file(&settings.model)));
    if let (Some(model), Some(weights)) = (model, weights) {
        headroom::set_on(true);
        let key = cache::model_key(&model);
        drop(model);
        loop {
            let left = AtomicUsize::new(0);
            // Two results at most wait to be put together.
            let (send, results) = mpsc::sync_channel(2);
            std::thread::scope(|s| {
                let (weights, left) = (&weights, &left);
                for on in [On::Gpu, On::Cpu].into_iter().filter(|on| settings.on == On::Both || settings.on == *on) {
                    let send = send.clone();
                    left.fetch_add(1, Ordering::Relaxed);
                    s.spawn(move || {
                        crate::render::text_edges::utility_priority();
                        let worked = if on == On::Gpu { gpu_worker(weights, key, settings, &send) } else { cpu_worker(weights, key, settings, &send) };
                        if let Err(e) = worked {
                            warn(format!("the queue's {on:?} worker stopped: {e}"));
                        }
                        left.fetch_sub(1, Ordering::Relaxed);
                    });
                }
                drop(send);
                if settings.log {
                    s.spawn(move || {
                        while left.load(Ordering::Relaxed) > 0 {
                            log();
                        }
                    });
                }
                put_together(results);
            });
            // A map may have come after the workers saw the queue empty. One a worker gave up on is not taken up again.
            let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
            let s = state(&mut guard);
            s.making = None;
            if s.waiting.is_empty() {
                s.running = false;
                break;
            }
        }
        headroom::set_on(false);
        eprintln!("gorky17: scenery queue: empty");
        return;
    }
    // Without the model nothing can be made: the maps are dropped.
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The next tile, of the map being made or the next one that isn't kept yet. None when the queue is empty and
/// every worker done.
fn take(on: On, key: u64, settings: &Settings) -> Option<Taken> {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let s = state(&mut guard);
        let left = !s.waiting.is_empty() || s.making.as_ref().is_some_and(|m| m.next.load(Ordering::Relaxed) < m.tiles.count());
        if left && on == On::Cpu && settings.on == On::Both && !headroom::gpu_is_short() {
            guard = CHANGED.wait_timeout(guard, Duration::from_secs(1)).unwrap_or_else(|e| e.into_inner()).0;
            continue;
        }
        if let Some(making) = &s.making {
            let tile = making.next.fetch_add(1, Ordering::Relaxed);
            if tile < making.tiles.count() {
                s.busy += 1;
                return Some(Taken { making: making.clone(), tile });
            }
            s.making = None;
        }
        if s.looking || s.waiting.is_empty() && s.busy > 0 {
            guard = CHANGED.wait(guard).unwrap_or_else(|e| e.into_inner());
            continue;
        }
        let map = s.waiting.pop_front()?;
        s.looking = true;
        drop(guard);
        let file = cache::file(&settings.kept, &map.name, map.size, cache::key(key, &map.values));
        let new = !file.exists();
        if !new {
            eprintln!("gorky17: scenery queue: {} is kept already", map.name);
        }
        guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let s = state(&mut guard);
        s.looking = false;
        if new {
            s.making = Some(Arc::new(Making { tiles: Tiles::new(map.size), map, file, started: Instant::now(), next: AtomicUsize::new(0) }));
        }
        CHANGED.notify_all();
    }
}

fn gpu_worker(weights: &Weights, key: u64, settings: &Settings, send: &mpsc::SyncSender<Done>) -> Result<(), String> {
    let mut engine = None;
    let mut frame = 0;
    // What the turns before left over, or took too much: milliseconds.
    let mut over = 0.0;
    while let Some(taken) = take(On::Gpu, key, settings) {
        let (making, tile) = (&taken.making, taken.tile);
        let engine = match &mut engine {
            Some(e) => e,
            None => engine.insert(gpu::Gpu::new(&crate::platform::mac::display::metal()?.device, weights, Crew::Spare)?),
        };
        engine.begin(&making.tiles.cut(&making.map.values, tile), TILE)?;
        while !engine.finished() {
            let (room, until) = headroom::gpu_turn(&mut frame);
            // Room too short for a step adds up over the frames.
            let mut left = room + f64::min(over, engine.next());
            while !engine.finished() && left >= engine.next() && Instant::now() < until {
                let took = objc2::rc::autoreleasepool(|_| engine.advance(left.min(gpu::SLICE)))?;
                left -= took;
                GPU_MICROSECONDS.fetch_add((took * 1e3) as u32, Ordering::Relaxed);
            }
            over = left.clamp(-room, engine.next());
        }
        if send.send(Done { making: making.clone(), tile, on: On::Gpu, fine: engine.result() }).is_err() {
            break;
        }
    }
    Ok(())
}

fn cpu_worker(weights: &Weights, key: u64, settings: &Settings, send: &mpsc::SyncSender<Done>) -> Result<(), String> {
    let mut engine = None;
    while let Some(taken) = take(On::Cpu, key, settings) {
        let (making, tile) = (&taken.making, taken.tile);
        let engine = engine.get_or_insert_with(|| cpu::Cpu::new(weights, Crew::Spare));
        let fine = engine.run(&making.tiles.cut(&making.map.values, tile), TILE);
        if send.send(Done { making: making.clone(), tile, on: On::Cpu, fine }).is_err() {
            break;
        }
    }
    Ok(())
}

/// Puts the results together and writes each finished map, until the workers are gone.
fn put_together(results: mpsc::Receiver<Done>) {
    struct Part {
        making: Arc<Making>,
        assembly: Assembly,
        strips: Vec<Vec<u8>>,
        /// The tiles made on the GPU and on the CPU.
        made: [usize; 2],
    }
    // The CPU may still be at a map's last tile when the GPU is at the next map.
    let mut parts: Vec<Part> = Vec::new();
    for Done { making, tile, on, fine } in results {
        TILES_DONE.fetch_add(1, Ordering::Relaxed);
        let at = parts.iter().position(|p| Arc::ptr_eq(&p.making, &making)).unwrap_or_else(|| {
            let assembly = Assembly::new(&making.tiles);
            parts.push(Part { assembly, strips: Vec::new(), made: [0; 2], making: making.clone() });
            parts.len() - 1
        });
        let part = &mut parts[at];
        let (w, h) = (making.map.size.0 * SCALE, making.map.size.1 * SCALE);
        let strips = &mut part.strips;
        strips.resize(cache::strips(h), Vec::new());
        part.assembly.add(&making.tiles, tile, &fine, |i, strip| strips[i] = cache::pack_strip(w, &strip));
        part.made[(on == On::Cpu) as usize] += 1;
        if part.made.iter().sum::<usize>() < making.tiles.count() {
            continue;
        }
        let part = parts.swap_remove(at);
        match cache::write(&making.file, &cache::join((w, h), &part.strips)) {
            Ok(()) => eprintln!(
                "gorky17: scenery queue: {} made in {:.1} s, {} tiles on the GPU and {} on the CPU: {}",
                making.map.name,
                making.started.elapsed().as_secs_f64(),
                part.made[0],
                part.made[1],
                making.file.display()
            ),
            Err(e) => warn(format!("{}: {e}", making.file.display())),
        }
    }
}

/// A line on the second gone by: the game's frames, what they left free and what was made of it.
fn log() {
    let start = Instant::now();
    std::thread::sleep(Duration::from_secs(1));
    let s = headroom::seen();
    let (waiting, left) = {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let s = state(&mut guard);
        (s.waiting.len(), s.making.as_ref().map_or(0, |m| m.tiles.count().saturating_sub(m.next.load(Ordering::Relaxed))))
    };
    eprintln!(
        "gorky17: scenery queue: {:.0} fps of {:.0}, {} late; the game's thread {:.1} ms, the GPU done after {:.1} at most, {} times too late; given: {:.1} ms a frame of the GPU, {} cores; used: {:.0} ms of the GPU; {} tiles done, {left} left, then {waiting} maps",
        s.frames as f64 / start.elapsed().as_secs_f64(),
        1e3 / s.period,
        s.late,
        s.work,
        s.finished,
        s.gpu_late,
        s.room,
        s.cores,
        GPU_MICROSECONDS.swap(0, Ordering::Relaxed) as f64 / 1e3,
        TILES_DONE.swap(0, Ordering::Relaxed),
    );
}
