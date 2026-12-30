//! The pictures asked of the model (finer.rs), made in the background while the game runs, in what its frames leave
//! free (headroom.rs), and kept in `Saves/Cache/` (cache.rs).
//!
//! **The order** (`Rank`): the pictures of the location loaded last come first, each location's in the order they were asked
//! for, but the sets shown only together (the animated scenery's) last, one after the other. One queued for an earlier
//! location that the last one asks for too moves up to it, as if asked for only then. What is made ahead of any location
//! (from_launch.rs) comes after all of them.
//!
//! **Pausing:** a tile being made for an earlier location is given back as soon as there is one to make for the last
//! (`gives_way`): the engines ask between their steps. What the picture has of its other tiles is kept, and it goes on from there
//! when its turn comes. From the start of a loading screen (`loading_begins`) nothing of earlier locations is worked at
//! at all: the GPU and the CPU are the loading's, then the new location's (ahead.rs), until it is shown (`loading_ends`).
//!
//! **The work:** the GPU's
//! worker, the CPU's or both take their tiles one by one (with both, the CPU only while the GPU has little time: otherwise
//! it is much the slower and slows the GPU down); a third thread puts the results together and packs them strip by strip, so that
//! a picture never lies in memory whole. The workers and the engines' memory are gone once there was nothing to do for
//! `IDLE`.

use super::finer::{Slot, Uploader};
use super::tiles::{Assembly, ROWS, Source, Tiles};
use super::network::Network;
use super::ahead::Left;
use super::{Kind, On, Settings, cache, cpu, every_picture, gpu, headroom, warn};
use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak, mpsc};
use std::time::{Duration, Instant};

const IDLE: Duration = Duration::from_secs(20);
/// A loading screen holds the others up for no longer than this, should its end not be told.
const LOADING: Duration = Duration::from_secs(10);

/// A picture asked for.
pub struct Asked {
    kind: Kind,
    name: String,
    source: Source,
    wanted: Wanted,
    rank: Rank,
}

impl Asked {
    /// Before any location needs it.
    pub fn ahead(mut self) -> Asked {
        self.rank.location = AHEAD;
        self
    }
}

/// The place in the order: the greatest comes first, among equals the one asked for first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Rank {
    /// The number of the location it was asked for in: of the last one first.
    location: u32,
    /// Those shown only together (`finer::next_set`): the later the set the later, after those of none.
    set: Reverse<u32>,
}

/// What it is wanted for.
pub enum Wanted {
    /// To be shown, for as long as whoever asked is there.
    Shown(Weak<Slot>),
    /// Only to be kept. Dropped when it is, or can't be made.
    Kept(Left),
}

impl Asked {
    pub fn new(kind: Kind, name: String, source: Source, wanted: Wanted, set: u32) -> Asked {
        Asked { kind, name, source, wanted, rank: Rank { location: LOCATION.load(Ordering::Relaxed), set: Reverse(set) } }
    }
}

/// One being made.
struct Making {
    kind: Kind,
    name: String,
    source: Source,
    tiles: Tiles,
    file: PathBuf,
    now: Mutex<Now>,
}

/// How it stands with one. Locked after `STATE` where both are.
struct Now {
    rank: Rank,
    /// The tiles not taken, the next one last.
    left: Vec<usize>,
    /// When the first was taken.
    started: Option<Instant>,
    wanted: Vec<Wanted>,
}

impl Making {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Its rank, if there is a tile to take. `begin`: whether one may be begun now (`may_begin`).
    fn waits(&self, begin: bool) -> Option<Rank> {
        let now = self.now();
        (!now.left.is_empty() && (begin || now.started.is_some())).then_some(now.rank)
    }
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
    /// A loading screen is up, until then at the latest: only the last location's are made.
    loading: Option<Instant>,
}

impl State {
    /// The location whose pictures alone may be worked at now.
    fn only(&self) -> Option<u32> {
        self.loading.filter(|until| Instant::now() < *until).map(|_| LOCATION.load(Ordering::Relaxed))
    }
}

/// A tile taken, until its worker drops it.
struct Taken {
    making: Arc<Making>,
    tile: usize,
}

impl Taken {
    /// The tile is not made now: it is the picture's next one again.
    fn give_back(self) {
        super::log(|| format!("{:?} {}: a tile given back, others come first", self.making.kind, self.making.name));
        self.making.now().left.push(self.tile);
    }

    /// Whether another picture comes first by now, so that this tile should be given back.
    fn gives_way(&self, settings: &Settings) -> bool {
        let s = state();
        let own = self.making.now().rank.location;
        let begin = may_begin(settings);
        s.only().is_some_and(|only| own != only) || s.making.iter().filter_map(|m| m.waits(begin)).any(|r| r.location > own)
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        state().busy -= 1;
        CHANGED.notify_all();
    }
}

static STATE: Mutex<State> = Mutex::new(State { making: Vec::new(), busy: 0, running: false, loading: None });
static CHANGED: Condvar = Condvar::new();
/// Counted up at each location loaded; before the first the main menu's.
static LOCATION: AtomicU32 = AtomicU32::new(AHEAD + 1);
/// `Rank::location` of what no location has asked for yet (from_launch.rs).
const AHEAD: u32 = 0;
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

/// A loading screen appears: everything queued or being made waits.
pub fn loading_begins() {
    if super::settings().is_none() || every_picture::runs() {
        return;
    }
    super::from_launch::over();
    new_location();
    let mut s = state();
    s.loading = Some(Instant::now() + LOADING);
    super::log(|| {
        let begun = s.making.iter().filter(|m| m.now().started.is_some()).count();
        format!("a loading screen: {} pictures wait, {begun} of them begun", s.making.len())
    });
}

/// The location is shown, or about to be: what waited goes on after its pictures.
pub fn loading_ends() {
    if state().loading.take().is_some() {
        CHANGED.notify_all();
    }
}

/// The calling thread leaves the fast cores to the game, unless there is none (every_picture.rs).
fn lower_priority() {
    if !every_picture::runs() {
        crate::render::text_edges::utility_priority();
    }
}

pub fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    let started = std::thread::Builder::new().name(name.into()).spawn(|| {
        lower_priority();
        f();
    });
    if let Err(e) = started {
        warn(format!("no thread: {e}"));
    }
}

/// Hands out what is asked for from the kept pictures, or queues it, for as long as the game runs.
pub fn look_up(asked: mpsc::Receiver<Asked>) {
    let (Some(settings), true, Some(uploader)) = (super::settings(), super::model_is_there(), Uploader::new()) else { return };
    // The last map's key: every frame of its animated scenery needs it.
    let mut picture: (Weak<Vec<u32>>, u64) = (Weak::new(), 0);
    for Asked { kind, name, source, wanted, rank } in asked {
        if picture.0.upgrade().is_none_or(|p| !Arc::ptr_eq(&p, &source.picture)) {
            picture = (Arc::downgrade(&source.picture), cache::key(&source.picture));
        }
        let key = match &source.part {
            Some((at, _, colours)) => cache::part_key(picture.1, *at, colours),
            None => picture.1,
        };
        let file = settings.kept(kind, &cache::stem(&name, source.asked(), key));
        let there = match &wanted {
            Wanted::Shown(_) => hand_out(&uploader, &file, &source, kind, std::slice::from_ref(&wanted), true),
            Wanted::Kept(_) => file.exists(),
        };
        if there || matches!(wanted, Wanted::Shown(_)) && !may_begin(settings) {
            continue;
        }
        let mut s = state();
        if let Some(at) = s.making.iter().position(|m| m.file == file) {
            let mut now = s.making[at].now();
            now.wanted.push(wanted);
            if rank.location > now.rank.location {
                now.rank = rank;
                drop(now);
                // As if asked for only now: not before what the location asked for first.
                let making = s.making.remove(at);
                s.making.push(making);
                CHANGED.notify_all();
            }
            continue;
        }
        let tiles = Tiles::new(&source);
        if tiles.count() == 0 {
            continue;
        }
        let now = Mutex::new(Now { rank, left: (0..tiles.count()).rev().collect(), started: None, wanted: vec![wanted] });
        s.making.push(Arc::new(Making { kind, name, tiles, source, file, now }));
        if !s.running {
            s.running = true;
            spawn("finer pictures queue", run);
        }
        drop(s);
        CHANGED.notify_all();
    }
}

/// Reads the kept picture `file` onto the GPU for those of `wanted` that still show it. False if there is none, or it is damaged.
fn hand_out(uploader: &Uploader, file: &Path, source: &Source, kind: Kind, wanted: &[Wanted], kept: bool) -> bool {
    let slots = wanted.iter().filter_map(|w| match w {
        Wanted::Shown(slot) => slot.upgrade(),
        Wanted::Kept(_) => None,
    });
    let slots: Vec<Arc<Slot>> = slots.collect();
    if slots.is_empty() {
        return file.exists();
    }
    let Ok(bytes) = std::fs::read(file) else { return false };
    let size = super::fine(source.asked());
    // Only a map is never drawn much smaller than it is.
    let levels = !matches!(kind, Kind::Backgrounds | Kind::AnimatedScenery);
    let Some(upload) = uploader.begin(size, levels) else {
        warn(format!("no texture of {}x{}", size.0, size.1));
        return true;
    };
    let read = cache::strips(&bytes, size, |i, strip| upload.rows(i * ROWS, strip)).is_some();
    if !read {
        warn(format!("{} is damaged: made again", file.display()));
        let _ = std::fs::remove_file(file);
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
    let Some(network) = super::network(settings) else { return };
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
                    lower_priority();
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
        s.making.retain(|m| m.now().started.is_none());
        if s.making.is_empty() {
            s.running = false;
            return;
        }
    }
}

/// Whether a picture may be begun now: while the game is played only if the player lets it.
fn may_begin(settings: &Settings) -> bool {
    settings.while_playing || headroom::is_free() || headroom::in_video()
}

/// Forgets a location's pictures not begun, if they may no longer be.
pub fn forget() {
    if super::settings().is_some_and(|s| !may_begin(s)) {
        state().making.retain(|m| Some(m.now()).is_some_and(|now| now.started.is_some() || now.rank.location == AHEAD));
    }
}

/// The one of those `waiting` that comes first; `only`: of this location alone.
fn first<T>(waiting: Vec<(Rank, T)>, only: Option<u32>) -> Option<T> {
    // Of equals the last is the greatest: from behind it is the one asked for first.
    waiting.into_iter().rev().filter(|(r, _)| only.is_none_or(|only| r.location == only)).max_by_key(|(r, _)| *r).map(|(_, m)| m)
}

/// The next tile for the worker `on`. None when there was none for `IDLE`.
fn take(on: On, settings: &Settings) -> Option<Taken> {
    let mut s = state();
    let mut since = Instant::now();
    loop {
        let (begin, only) = (may_begin(settings), s.only());
        let waiting: Vec<(Rank, &Arc<Making>)> = s.making.iter().filter_map(|m| Some((m.waits(begin)?, m))).collect();
        let left = !waiting.is_empty();
        let next = first(waiting, only).cloned();
        let helps = on != On::Processor || settings.on != On::Both || headroom::gpu_is_short();
        if let Some(making) = next.filter(|_| helps) {
            let mut now = making.now();
            if let Some(tile) = now.left.pop() {
                now.started.get_or_insert_with(Instant::now);
                drop(now);
                s.busy += 1;
                return Some(Taken { making, tile });
            }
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
    let mut engine = gpu::Gpu::new(&crate::platform::mac::display::metal()?.device, network, settings.full)?;
    let mut frame = 0;
    // What the turns before left over, or took too much: milliseconds.
    let mut over = 0.0;
    'tiles: while let Some(taken) = take(On::Gpu, settings) {
        let (making, tile) = (&taken.making, taken.tile);
        engine.begin(&making.tiles.cut(&making.source, tile), making.tiles.side)?;
        while !engine.finished() {
            let (room, until) = headroom::gpu_turn(&mut frame);
            // Room too short for a step adds up over the frames.
            let mut left = room + f64::min(over, engine.next());
            while !engine.finished() && left >= engine.next() && Instant::now() < until {
                if taken.gives_way(settings) {
                    taken.give_back();
                    continue 'tiles;
                }
                let took = objc2::rc::autoreleasepool(|_| engine.advance(left.min(headroom::slice())))?;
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
        let Some(fine) = engine.run(&making.tiles.cut(&making.source, tile), making.tiles.side, || taken.gives_way(settings)) else {
            taken.give_back();
            continue;
        };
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
        let (wanted, started) = {
            let mut now = making.now();
            (std::mem::take(&mut now.wanted), now.started)
        };
        hand_out(uploader, &making.file, &making.source, making.kind, &wanted, false);
        for wanted in wanted {
            if let Wanted::Kept(left) = wanted {
                left.done();
            }
        }
        if settings.log || making.kind == Kind::Backgrounds {
            let took = started.map_or(0.0, |t| t.elapsed().as_secs_f64());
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
        (s.making.len(), s.making.iter().map(|m| m.now().left.len()).sum::<usize>())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_location_comes_first() {
        let rank = |location, set| Rank { location, set: Reverse(set) };
        let waiting = || vec![(rank(1, 0), "old"), (rank(2, 7), "water"), (rank(2, 0), "map"), (rank(2, 0), "texture"), (rank(2, 3), "lamp")];
        assert_eq!(first(waiting(), None), Some("map"));
        assert_eq!(first(waiting().split_off(4), None), Some("lamp"));
        assert_eq!(first(vec![(rank(2, 7), "water"), (rank(2, 3), "lamp"), (rank(1, 0), "old")], None), Some("lamp"));
        // While one is loaded the others' wait, even if there is nothing else.
        assert_eq!(first(waiting(), Some(1)), Some("old"));
        assert_eq!(first(waiting(), Some(3)), None);
    }
}
