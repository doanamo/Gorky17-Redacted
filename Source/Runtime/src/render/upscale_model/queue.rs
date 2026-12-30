//! The pictures asked of the model (finer.rs), made in the background while the game runs, in what its frames leave
//! free (headroom.rs), and kept in `Saves/Cache/` (cache.rs).
//!
//! The pictures of the location loaded last come first, each location's in the order they were asked for, but the sets
//! shown only together (the animated scenery's) last, one after the other. The GPU's
//! worker, the CPU's or both take their tiles one by one (with both, the CPU only while the GPU has little time: otherwise
//! it is much the slower and slows the GPU down); a third thread puts the results together and packs them strip by strip, so that
//! a picture never lies in memory whole. The workers and the engines' memory are gone once there was nothing to do for
//! `IDLE`.

use super::finer::{Kind, Slot, Uploader};
use super::tiles::{Assembly, ROWS, Source, Tiles};
use super::network::Network;
use super::{On, Settings, cache, cpu, gpu, headroom, warn};
use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak, mpsc};
use std::time::{Duration, Instant};

const IDLE: Duration = Duration::from_secs(20);

/// A picture asked for.
pub struct Asked {
    kind: Kind,
    name: String,
    source: Source,
    slot: Weak<Slot>,
    location: u32,
    set: u32,
}

impl Asked {
    pub fn new(kind: Kind, name: String, source: Source, slot: Weak<Slot>, set: u32) -> Asked {
        Asked { kind, name, source, slot, location: LOCATION.load(Ordering::Relaxed), set }
    }
}

/// One being made.
struct Making {
    kind: Kind,
    name: String,
    source: Source,
    tiles: Tiles,
    file: PathBuf,
    location: u32,
    set: u32,
    /// The next tile to take.
    next: AtomicUsize,
    /// When the first was taken.
    started: Mutex<Option<Instant>>,
    slots: Mutex<Vec<Weak<Slot>>>,
}

/// A tile's result.
struct Done {
    making: Arc<Making>,
    tile: usize,
    on: On,
    fine: Vec<u32>,
}

struct State {
    /// Those with tiles left or not yet put together.
    making: Vec<Arc<Making>>,
    /// The workers at a tile: as long as there is one the others stay.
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
        state().busy -= 1;
        CHANGED.notify_all();
    }
}

static STATE: Mutex<State> = Mutex::new(State { making: Vec::new(), busy: 0, running: false });
static CHANGED: Condvar = Condvar::new();
/// Counted up at each location loaded.
static LOCATION: AtomicU32 = AtomicU32::new(0);
/// The tiles done and the GPU's microseconds since the log's last line.
static TILES_DONE: AtomicU32 = AtomicU32::new(0);
static GPU_MICROSECONDS: AtomicU32 = AtomicU32::new(0);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A location is loaded: what is asked for from now on comes before what was.
pub fn new_location() {
    LOCATION.fetch_add(1, Ordering::Relaxed);
}

pub fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    let started = std::thread::Builder::new().name(name.into()).spawn(|| {
        crate::render::text_edges::utility_priority();
        f();
    });
    if let Err(e) = started {
        warn(format!("no thread: {e}"));
    }
}

/// Hands out what is asked for from the kept pictures, or queues it, for as long as the game runs.
pub fn look_up(asked: mpsc::Receiver<Asked>) {
    let (Some(settings), Some(model), Some(uploader)) = (super::settings(), super::model_key(), Uploader::new()) else { return };
    // The last map's key: every frame of its animated scenery needs it.
    let mut picture: (Weak<Vec<u32>>, u64) = (Weak::new(), 0);
    for Asked { kind, name, source, slot, location, set } in asked {
        if picture.0.upgrade().is_none_or(|p| !Arc::ptr_eq(&p, &source.picture)) {
            picture = (Arc::downgrade(&source.picture), cache::key(model, &source.picture));
        }
        let key = match &source.part {
            Some(([x, y], _, colours)) => cache::key(picture.1 ^ (*x as u32 as u64) << 32 ^ *y as u32 as u64, colours),
            None => picture.1,
        };
        let file = cache::file(&settings.kept_in(kind), &name, source.asked(), key);
        if hand_out(&uploader, &file, &source, kind, &[slot.clone()], true) {
            continue;
        }
        let mut s = state();
        if let Some(making) = s.making.iter().find(|m| m.file == file) {
            making.slots.lock().unwrap_or_else(|e| e.into_inner()).push(slot);
            continue;
        }
        let tiles = Tiles::new(&source);
        if tiles.count() == 0 {
            continue;
        }
        s.making.push(Arc::new(Making { kind, name, tiles, source, file, location, set, next: AtomicUsize::new(0), started: Mutex::new(None), slots: Mutex::new(vec![slot]) }));
        if !s.running {
            s.running = true;
            spawn("finer pictures queue", run);
        }
        drop(s);
        CHANGED.notify_all();
    }
}

/// Reads the kept picture `file` onto the GPU for those of `slots` still wanted. False if there is none, or it is damaged.
fn hand_out(uploader: &Uploader, file: &Path, source: &Source, kind: Kind, slots: &[Weak<Slot>], kept: bool) -> bool {
    let Ok(bytes) = std::fs::read(file) else { return false };
    let slots: Vec<Arc<Slot>> = slots.iter().filter_map(Weak::upgrade).collect();
    if slots.is_empty() {
        return true;
    }
    let size = super::fine(source.asked());
    // Only a map is never drawn much smaller than it is.
    let levels = kind != Kind::Scenery;
    let Some(upload) = uploader.begin(size, levels) else {
        warn(format!("no texture of {}x{}", size.0, size.1));
        return true;
    };
    let read = cache::strips(&bytes, size, |i, strip| upload.rows(i * ROWS, strip)).is_some();
    if !read {
        warn(format!("{} is damaged: made again", file.display()));
        return false;
    }
    if upload.finish(&slots, kept).is_none() {
        warn("the GPU takes no picture".into());
    }
    true
}

/// Works until there was nothing to do for `IDLE`.
fn run() {
    let (Some(settings), Some(uploader)) = (super::settings(), Uploader::new()) else { return };
    let network = std::fs::read(&settings.file).ok().and_then(|bytes| settings.model.read(&bytes));
    let Some(network) = network else { return };
    loop {
        headroom::set_on(true);
        let left = AtomicUsize::new(0);
        // Two results at most wait to be put together.
        let (send, results) = mpsc::sync_channel(2);
        std::thread::scope(|s| {
            let (network, left) = (&network, &left);
            for on in [On::Gpu, On::Processor].into_iter().filter(|on| settings.on == On::Both || settings.on == *on) {
                let send = send.clone();
                left.fetch_add(1, Ordering::Relaxed);
                s.spawn(move || {
                    crate::render::text_edges::utility_priority();
                    let worked = if on == On::Gpu { gpu_worker(network, settings, &send) } else { cpu_worker(network, settings, &send) };
                    if let Err(e) = worked {
                        warn(format!("the {on:?} worker stopped: {e}"));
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
            put_together(results, &uploader, settings);
        });
        headroom::set_on(false);
        let mut s = state();
        // A worker that stopped leaves its picture unfinished: not taken up again.
        s.making.retain(|m| m.next.load(Ordering::Relaxed) == 0);
        if s.making.is_empty() {
            s.running = false;
            return;
        }
    }
}

/// The next tile for the worker `on`. None when there was none for `IDLE`.
fn take(on: On, settings: &Settings) -> Option<Taken> {
    let mut s = state();
    let mut since = Instant::now();
    loop {
        let next = s.making.iter().filter(|m| m.next.load(Ordering::Relaxed) < m.tiles.count()).min_by_key(|m| (Reverse(m.location), m.set)).cloned();
        let helps = on != On::Processor || settings.on != On::Both || headroom::gpu_is_short();
        let left = next.is_some();
        if let Some(making) = next.filter(|_| helps) {
            let tile = making.next.fetch_add(1, Ordering::Relaxed);
            making.started.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Instant::now);
            s.busy += 1;
            return Some(Taken { making, tile });
        }
        if s.busy > 0 || left {
            since = Instant::now();
        } else if since.elapsed() > IDLE {
            return None;
        }
        s = CHANGED.wait_timeout(s, Duration::from_secs(1)).unwrap_or_else(|e| e.into_inner()).0;
    }
}

fn gpu_worker(network: &Network, settings: &Settings, send: &mpsc::SyncSender<Done>) -> Result<(), String> {
    let mut engine = gpu::Gpu::new(&crate::platform::mac::display::metal()?.device, network)?;
    let mut frame = 0;
    // What the turns before left over, or took too much: milliseconds.
    let mut over = 0.0;
    while let Some(taken) = take(On::Gpu, settings) {
        let (making, tile) = (&taken.making, taken.tile);
        engine.begin(&making.tiles.cut(&making.source, tile), making.tiles.side)?;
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

fn cpu_worker(network: &Network, settings: &Settings, send: &mpsc::SyncSender<Done>) -> Result<(), String> {
    let mut engine = None;
    while let Some(taken) = take(On::Processor, settings) {
        let (making, tile) = (&taken.making, taken.tile);
        let engine = engine.get_or_insert_with(|| cpu::Engine::new(network));
        let fine = engine.run(&making.tiles.cut(&making.source, tile), making.tiles.side);
        if send.send(Done { making: making.clone(), tile, on: On::Processor, fine }).is_err() {
            break;
        }
    }
    Ok(())
}

/// Puts the results together, writes each finished picture and hands it out, until the workers are gone.
fn put_together(results: mpsc::Receiver<Done>, uploader: &Uploader, settings: &Settings) {
    struct Part {
        making: Arc<Making>,
        assembly: Assembly,
        strips: Vec<Vec<u8>>,
        /// The tiles made on the GPU and on the CPU.
        made: [usize; 2],
    }
    let mut parts: Vec<Part> = Vec::new();
    for Done { making, tile, on, fine } in results {
        TILES_DONE.fetch_add(1, Ordering::Relaxed);
        let (w, h) = making.tiles.fine();
        let at = parts.iter().position(|p| Arc::ptr_eq(&p.making, &making)).unwrap_or_else(|| {
            let mut strips = vec![Vec::new(); cache::count(h)];
            let assembly = Assembly::new(&making.tiles, |i, strip| strips[i] = cache::pack_strip(w, &strip));
            parts.push(Part { assembly, strips, made: [0; 2], making: making.clone() });
            parts.len() - 1
        });
        let part = &mut parts[at];
        let strips = &mut part.strips;
        part.assembly.add(&making.tiles, tile, &fine, |i, strip| strips[i] = cache::pack_strip(w, &strip));
        part.made[(on == On::Processor) as usize] += 1;
        if part.made.iter().sum::<usize>() < making.tiles.count() {
            continue;
        }
        let part = parts.swap_remove(at);
        let written = cache::write(&making.file, &cache::join((w, h), &part.strips));
        // From here on one asked for again is found among the kept.
        state().making.retain(|m| !Arc::ptr_eq(m, &making));
        if let Err(e) = written {
            warn(format!("{}: {e}", making.file.display()));
            continue;
        }
        let slots = std::mem::take(&mut *making.slots.lock().unwrap_or_else(|e| e.into_inner()));
        hand_out(uploader, &making.file, &making.source, making.kind, &slots, false);
        if settings.log || making.source.part.is_none() && making.kind == Kind::Scenery {
            let took = making.started.lock().unwrap_or_else(|e| e.into_inner()).map_or(0.0, |t| t.elapsed().as_secs_f64());
            let (w, h) = making.source.asked();
            eprintln!("gorky17: finer {:?} {} {w}x{h} made by {:?} in {took:.1} s: {} tiles of {} on the GPU, {} on the CPU", making.kind, making.name, settings.model, part.made[0], making.tiles.side, part.made[1]);
        }
    }
}

/// A line on the second gone by: the game's frames, what they left free and what was made of it.
fn log() {
    let start = Instant::now();
    std::thread::sleep(Duration::from_secs(1));
    let s = headroom::seen();
    let done = TILES_DONE.swap(0, Ordering::Relaxed);
    let (pictures, tiles) = {
        let s = state();
        (s.making.len(), s.making.iter().map(|m| m.tiles.count().saturating_sub(m.next.load(Ordering::Relaxed))).sum::<usize>())
    };
    if done == 0 && pictures == 0 {
        return;
    }
    eprintln!(
        "gorky17: finer pictures: {:.0} fps of {:.0}, {} late; the game's thread {:.1} ms, the GPU done after {:.1} at most, {} times too late; given: {:.1} ms a frame of the GPU, {} cores; used: {:.0} ms of the GPU; {done} tiles done, {tiles} left of {pictures} pictures",
        s.frames as f64 / start.elapsed().as_secs_f64(),
        1e3 / s.period,
        s.late,
        s.work,
        s.finished,
        s.gpu_late,
        s.room,
        s.cores,
        GPU_MICROSECONDS.swap(0, Ordering::Relaxed) as f64 / 1e3,
    );
}
