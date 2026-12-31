//! The pictures asked of the model (finer.rs), made in the background while the game runs, in what its frames leave
//! free (headroom.rs), and kept in `Saves/Cache/` (cache.rs).
//!
//! **The order** is that of `Need`: what is seen now or will be when the loading screen goes, then what the player soon opens or
//! meets, then what lies ahead. It is worked out tile by tile whenever a worker takes one (`Making::rank`), so it follows the camera: a map's
//! tiles in view come first, the others wait. What a location shows is its own (`Now::location`); what is made before
//! it is needed carries its place in the plan of what comes soon (`Ahead`, soon.rs).
//!
//! **An animation shows only once all its frames are made** (finer_frames.rs), so one is finished before the next is begun, the
//! nearest to the middle of the view first (`OPEN`).
//!
//! **Pausing:** a tile of something not needed yet is given back as soon as there is one that is (`gives_way`): the worker asks between
//! the steps. What the picture has of its other tiles is kept, and it goes on from there when its turn comes. From
//! the start of a loading screen (`loading_begins`) nothing but the new location's is worked at: the GPU is the
//! loading's, then the new location's (ahead.rs), until it is shown (`loading_ends`).
//!
//! **A map is shown as it grows:** the tiles done appear at once (partly.rs).
//!
//! **The work:** a worker has the GPU make tile after tile; another thread puts the results together and packs them strip by strip,
//! so that a picture never lies in memory whole. Both and the engine's memory are gone once there was nothing to do for `IDLE`.
//!
//! **A tile is made once** (`Settings::reuse`): many frames of an animation change nothing in one of their tiles, or the same as another frame.
//! What was made of a tile is held for as long as another picture waits for the same (`State::results`).

use super::finer::{Slot, Uploader};
use super::partly::Partly;
use super::tiles::{Assembly, ROWS, Source, Tiles};
use super::network::Network;
use super::ahead::Left;
use super::history::{self, Event, Line};
use super::{Kind, Settings, cache, every_picture, gpu, headroom, soon, warn};
use crate::render::scenery_depths::GameDepths;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak, mpsc};
use std::time::{Duration, Instant};

const IDLE: Duration = Duration::from_secs(20);
/// A loading screen holds the others up for no longer than this and the wait set, should its end not be told.
const LOADING: Duration = Duration::from_secs(10);

/// What a tile is needed for: **the order in which all is made**, the most important first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Need {
    /// The background's tiles in view.
    Seen,
    /// The textures of the characters and objects of the location: few, so they come before the many frames of the animations.
    Models,
    /// The background's animations in view.
    Moving,
    Portraits,
    Interface,
    /// Of what the party has: seen only once the inventory is opened.
    ItemIcons,
    // From here on what isn't needed yet (`is_urgent`).
    /// The other portraits and the rest of the interface: any may be opened next, and they are small.
    Small,
    /// Where the doors nearby lead: what is in view on arriving there.
    Nearby,
    /// The rest of the location's background.
    Map,
    /// The location's battles still to come, with their fighters.
    Battles,
    /// The location's animations out of view.
    Animations,
    /// The icons of items the party may still find.
    OtherIcons,
    /// The locations further on.
    Next,
    /// All the others of the game, where `neural-upscaler-frame-rate` gives them the time.
    Rest,
    /// Nothing asks for it any more, but it was begun.
    Left,
}

impl Need {
    fn is_urgent(self) -> bool {
        self <= Need::ItemIcons
    }
}

/// The place in the order: the smallest comes first, among equals the one asked for first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Rank {
    need: Need,
    order: u32,
    /// Those shown only together (`finer::next_set`): one set after the other, after those of none.
    set: u32,
}

/// The place of what is made before it is needed (soon.rs).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ahead {
    pub need: Need,
    /// Among those of the same need.
    pub order: u32,
    /// Only what lies in this part of the map (left, top, right, bottom), the others as `Need::Next`.
    pub near: Option<[i32; 4]>,
}

/// A picture asked for.
pub struct Asked {
    pub kind: Kind,
    pub name: String,
    pub source: Source,
    pub wanted: Wanted,
    /// `finer::next_set`, or 0.
    pub set: u32,
    /// None: the location or the screen shown now needs it.
    pub ahead: Option<Ahead>,
}

/// What it is wanted for.
pub enum Wanted {
    /// To be shown, for as long as whoever asked is there.
    Shown(Weak<Slot>),
    /// Only to be kept. Dropped when it is, or can't be made.
    Kept(Option<Left>),
}

impl Wanted {
    /// Whether something still waits to show it.
    fn is_shown(&self) -> bool {
        matches!(self, Wanted::Shown(slot) if slot.strong_count() > 0)
    }
}

/// One being made.
struct Making {
    kind: Kind,
    name: String,
    /// Its file's name, without the model.
    stem: String,
    source: Source,
    tiles: Tiles,
    /// The tiles' keys (`Tiles::keys`); empty where none is looked for elsewhere.
    keys: Vec<u64>,
    file: PathBuf,
    now: Mutex<Now>,
    /// What there is of it, shown while it grows: a map's.
    partly: OnceLock<Arc<Partly>>,
}

/// How it stands with one. Locked after `STATE` where both are.
struct Now {
    /// The number of the location that asked for it last (`LOCATION`).
    location: u32,
    set: u32,
    ahead: Option<Ahead>,
    /// The tiles not taken, and those not yet put together.
    left: Vec<usize>,
    open: Vec<usize>,
    /// When the first was taken.
    started: Option<Instant>,
    wanted: Vec<Wanted>,
    past: Past,
}

/// What happened to it, for the history (history.rs).
struct Past {
    asked: Instant,
    /// Its place in the order when nothing needed it yet.
    planned: Option<(Need, u32)>,
    /// How often a tile was given back, and what for the last time.
    given_back: (u32, String),
    /// The loading screen stayed as long as it may, and went without it.
    in_vain: bool,
    /// There was a file, but a damaged one.
    damaged: bool,
    missed: Option<Missed>,
}

/// It is on the screen, or was, without the model's picture.
struct Missed {
    /// The location, for how long that was shown, and how long the picture was missing by the last look.
    here: String,
    in_location: Duration,
    missing: Duration,
    looked: Instant,
    /// How it stood then.
    planned: Option<(Need, u32)>,
    asked: Duration,
    begun: Option<Duration>,
    tiles: (usize, usize),
    /// Of an animation: the frames that weren't made.
    frames: usize,
}

/// What the order depends on, as it is now.
#[derive(Clone, Copy)]
struct Sight {
    location: u32,
    /// The part of the map in view. None: not known.
    view: Option<[i32; 4]>,
    /// The animation begun last (its set).
    open: u32,
}

impl Sight {
    fn now() -> Sight {
        Sight { location: LOCATION.load(Ordering::Relaxed), view: *VIEW.lock().unwrap_or_else(|e| e.into_inner()), open: OPEN.load(Ordering::Relaxed) }
    }
}

pub fn meet(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// In steps of 64 pixels.
pub fn distance(a: [i32; 2], b: [i32; 2]) -> u32 {
    (((a[0] - b[0]) as f32).hypot((a[1] - b[1]) as f32) / 64.0) as u32
}

fn middle(r: [i32; 4]) -> [i32; 2] {
    [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]
}

/// The place in the order of a tile of a picture of `kind` that covers `covers` of its map. `corner`: a frame's, the same for all of its
/// animation, whatever their sizes.
fn rank(kind: Kind, covers: [i32; 4], corner: Option<[i32; 2]>, now: &Now, sight: Sight) -> Rank {
    let here = now.location == sight.location;
    let shown = now.wanted.iter().any(Wanted::is_shown);
    let away = sight.view.filter(|v| !meet(*v, covers)).map(|v| distance(middle(v), middle(covers)));
    // Those the location asked for as it was loaded, what is on the screen first; the others ahead of any.
    let small = |need, other: (Need, u32)| Some(if shown || here { (need, (!shown) as u32) } else { other });
    let own = match kind {
        Kind::Portraits => small(Need::Portraits, (Need::Small, 0)),
        Kind::Interface => small(Need::Interface, (Need::Small, 1)),
        Kind::ItemIcons => small(Need::ItemIcons, (Need::OtherIcons, 0)),
        Kind::Textures => (here && now.ahead.is_none() || shown).then_some((Need::Models, (!shown) as u32)),
        Kind::Backgrounds if here => Some(away.map_or((Need::Seen, 0), |d| (Need::Map, d))),
        // A frame only shows on a finished map. The animation begun is finished first.
        Kind::AnimatedScenery if here => {
            let far = sight.view.zip(corner).map_or(0, |(view, corner)| distance(middle(view), corner));
            let order = if now.set > 0 && now.set == sight.open { 0 } else { 1 + far };
            Some((if away.is_some() { Need::Animations } else { Need::Moving }, order))
        }
        _ => None,
    };
    let ahead = now.ahead.map(|a| match a.near {
        Some(near) if !meet(near, covers) => (Need::Next, 0),
        _ => (a.need, a.order),
    });
    let (need, order) = own.into_iter().chain(ahead).min().unwrap_or((Need::Left, 0));
    Rank { need, order, set: now.set }
}

impl Making {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn rank(&self, now: &Now, tile: usize, sight: Sight) -> Rank {
        rank(self.kind, self.tiles.covers(tile), self.source.part.as_ref().map(|p| p.0), now, sight)
    }

    /// The first of its places in the order.
    fn place(&self, now: &Now, sight: Sight) -> Option<(Need, u32)> {
        now.left.iter().chain(&now.open).map(|&t| self.rank(now, t, sight)).min().map(|r| (r.need, r.order))
    }

    /// The part of the map of a tile that is on the screen now but not made; anything, for a picture that is on no map.
    fn missing(&self, now: &Now, sight: Sight) -> Option<[i32; 4]> {
        let drawn = |w: &Wanted| matches!(w, Wanted::Shown(slot) if slot.upgrade().is_some_and(|s| s.is_missed()));
        let mut missing = now.left.iter().chain(&now.open).map(|&t| self.tiles.covers(t));
        if !on_a_map(self.kind) {
            return missing.next().filter(|_| now.wanted.iter().any(drawn));
        }
        let [left, top, right, bottom] = sight.view.filter(|_| now.location == sight.location && now.wanted.iter().any(Wanted::is_shown))?;
        missing.find(|covers| meet(*covers, [left + AROUND, top + AROUND, right - AROUND, bottom - AROUND]))
    }

    /// It is on the screen without the model's picture. `frames`: those left of its animation, which it stands for.
    fn miss(&self, now: &mut Now, covers: [i32; 4], frames: usize) {
        let look = Instant::now();
        if let Some(missed) = &mut now.past.missed {
            // Not the time it wasn't on the screen.
            missed.missing += look.duration_since(missed.looked).min(LOOK);
            missed.looked = look;
            return;
        }
        let (here, all) = (soon::here(), self.tiles.count());
        now.past.missed = Some(Missed {
            in_location: SHOWN.lock().unwrap_or_else(|e| e.into_inner()).map_or(Duration::ZERO, |t| t.elapsed()),
            missing: Duration::ZERO,
            looked: look,
            planned: now.past.planned.or_else(|| history::planned(&here, self.kind, covers)),
            asked: now.past.asked.elapsed(),
            begun: now.started.map(|t| t.elapsed()),
            tiles: (all - now.left.len() - now.open.len(), all),
            frames,
            here,
        });
    }

    /// The line that tells how it was missing. None if it wasn't.
    fn missed(&self, now: &mut Now, end: &'static str) -> Option<Line> {
        let missed = now.past.missed.take()?;
        let reason = match (missed.planned.is_some(), missed.begun.is_some()) {
            (false, false) => "not planned",
            (false, true) => "not planned, begun as it was needed",
            (true, false) => "planned, not begun",
            (true, true) => "planned, begun, not finished",
        };
        let mut line = self.line(now, Event::Missed, missed.here, missed.planned, reason, missed.asked, missed.begun);
        if missed.frames > 0 {
            line.notes.push(format!("an animation, {} frames left", missed.frames));
        }
        Some(Line { missing: Some(missed.missing), in_location: Some(missed.in_location), tiles: missed.tiles, end, ..line })
    }

    fn line(&self, now: &Now, event: Event, here: String, planned: Option<(Need, u32)>, reason: &'static str, asked: Duration, begun: Option<Duration>) -> Line {
        let notes = [(now.past.in_vain, "the loading screen went without it"), (now.past.damaged, "its file was damaged")];
        Line {
            event,
            here,
            kind: self.kind,
            stem: self.stem.clone(),
            planned,
            reason,
            missing: None,
            in_location: None,
            asked,
            begun,
            tiles: (self.tiles.count(), self.tiles.count()),
            given_back: now.past.given_back.clone(),
            end: "-",
            notes: notes.into_iter().filter(|n| n.0).map(|n| n.1.to_string()).collect(),
        }
    }

    /// Its tile that comes first, if there is one to take. `begin`: whether one may be begun now (`may_begin`).
    fn waits(&self, begin: bool, sight: Sight) -> Option<(Rank, usize)> {
        let now = self.now();
        if !begin && now.started.is_none() {
            return None;
        }
        // A picture's tiles differ only on a map.
        let some = if self.kind == Kind::Backgrounds { now.left.len() } else { 1 };
        now.left.iter().take(some).map(|&tile| (self.rank(&now, tile, sight), tile)).min()
    }
}

/// A tile's result.
struct Done {
    making: Arc<Making>,
    tile: usize,
    fine: Arc<Vec<u32>>,
}

struct State {
    /// Those with tiles left or not yet put together.
    making: Vec<Arc<Making>>,
    /// The workers at a tile: as long as there is one the others stay.
    busy: usize,
    running: bool,
    /// A loading screen is up, until then at the latest: only the last location's are made.
    loading: Option<Instant>,
    /// What was made of tiles that others wait for too, by their keys: at most `RESULTS`.
    results: Vec<(u64, Arc<Vec<u32>>)>,
}

impl State {
    /// Whether a picture waits for a tile of this key.
    fn waits_for(&self, key: u64) -> bool {
        self.making.iter().any(|m| m.keys.contains(&key) && m.now().left.iter().any(|&t| m.keys[t] == key))
    }

    /// Holds what was made of tile `tile` of `making` if another waits for the same, and lets go of what none waits for any more.
    fn hold(&mut self, making: &Making, tile: usize, fine: &Arc<Vec<u32>>) {
        let mut results = std::mem::take(&mut self.results);
        results.retain(|(key, _)| self.waits_for(*key));
        if let Some(&key) = making.keys.get(tile)
            && results.len() < RESULTS && results.iter().all(|r| r.0 != key) && self.waits_for(key)
        {
            results.push((key, fine.clone()));
        }
        self.results = results;
    }

    /// What was made before of the same as tile `tile` of `making`.
    fn made_before(&self, making: &Making, tile: usize) -> Option<Arc<Vec<u32>>> {
        let key = making.keys.get(tile)?;
        self.results.iter().find(|r| r.0 == *key).map(|r| r.1.clone())
    }

    /// Whether only the last location's pictures may be worked at now.
    fn is_loading(&self) -> bool {
        self.loading.is_some_and(|until| Instant::now() < until)
    }

    /// The tile that comes first, with its picture.
    fn first(&self, begin: bool, sight: Sight) -> Option<(Rank, usize, Arc<Making>)> {
        let loading = self.is_loading();
        let may = self.making.iter().filter(|m| !loading || m.now().location == sight.location);
        may.filter_map(|m| m.waits(begin, sight).map(|(rank, tile)| (rank, tile, m))).min_by_key(|(rank, ..)| *rank).map(|(rank, tile, m)| (rank, tile, m.clone()))
    }
}

/// A tile taken, until its worker drops it.
struct Taken {
    making: Arc<Making>,
    tile: usize,
}

impl Taken {
    /// The tile is not made now: it is the picture's next one again.
    fn give_back(self, settings: &Settings) {
        super::log(|| format!("{:?} {}: a tile given back, others come first", self.making.kind, self.making.name));
        let first = state().first(may_begin(settings), Sight::now()).map_or("a loading screen".into(), |(rank, _, m)| format!("{:?} {}", rank.need, m.stem));
        let mut now = self.making.now();
        now.past.given_back = (now.past.given_back.0 + 1, first);
        now.left.push(self.tile);
        now.open.retain(|t| *t != self.tile);
    }

    /// Whether something is needed now and this tile isn't, so that it should be given back.
    fn gives_way(&self, settings: &Settings) -> bool {
        let (s, sight) = (state(), Sight::now());
        let (own, here) = {
            let now = self.making.now();
            (self.making.rank(&now, self.tile, sight), now.location == sight.location)
        };
        s.is_loading() && !here || !own.need.is_urgent() && s.first(may_begin(settings), sight).is_some_and(|(r, ..)| r.need.is_urgent())
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        state().busy -= 1;
        CHANGED.notify_all();
    }
}

static STATE: Mutex<State> = Mutex::new(State { making: Vec::new(), busy: 0, running: false, loading: None, results: Vec::new() });
static CHANGED: Condvar = Condvar::new();
/// The most tiles' results held for others: 16 MB each.
const RESULTS: usize = 8;
/// Counted up at each location loaded.
static LOCATION: AtomicU32 = AtomicU32::new(0);
/// When the last loading screen went.
static SHOWN: Mutex<Option<Instant>> = Mutex::new(None);
/// The longest time between two looks at the screen that counts as missing (`Making::miss`).
const LOOK: Duration = Duration::from_millis(500);
/// The part of the location's map in view, and `AROUND` it: the party walks, so what comes into view next as well.
const AROUND: i32 = 48;
static VIEW: Mutex<Option<[i32; 4]>> = Mutex::new(None);
/// The set of the animation begun last.
static OPEN: AtomicU32 = AtomicU32::new(0);
/// Those asked for and not yet looked up.
pub static ASKED: AtomicUsize = AtomicUsize::new(0);
/// The tiles done and the GPU's microseconds since the log's last line.
static TILES_DONE: AtomicU32 = AtomicU32::new(0);
static GPU_MICROSECONDS: AtomicU32 = AtomicU32::new(0);
/// The tiles taken from `State::results` instead of made, in all.
static REUSED: AtomicUsize = AtomicUsize::new(0);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A location is loaded: what is asked for from now on is its own.
pub fn new_location() {
    if history::on() {
        history::write(leave("the location was left first"));
        *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
    LOCATION.fetch_add(1, Ordering::Relaxed);
    *VIEW.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The part of the map in view now (left, top, right, bottom).
pub fn look(view: [i32; 4]) {
    *VIEW.lock().unwrap_or_else(|e| e.into_inner()) = Some([view[0] - AROUND, view[1] - AROUND, view[2] + AROUND, view[3] + AROUND]);
}

/// What the screen that goes away now was still missing.
fn leave(end: &'static str) -> Vec<Line> {
    let making = state().making.clone();
    let missed = |m: Arc<Making>| {
        let mut now = m.now();
        let line = m.missed(&mut now, end);
        now.past.in_vain = false;
        line
    };
    making.into_iter().filter_map(missed).collect()
}

/// The same as the program ends: other threads may have been stopped anywhere.
pub fn leave_last() {
    let Some(making) = STATE.try_lock().ok().filter(|_| history::on()).map(|s| s.making.clone()) else { return };
    let missed = |m: Arc<Making>| m.now.try_lock().ok().and_then(|mut now| m.missed(&mut now, "the game ended first"));
    history::write_last(making.into_iter().filter_map(missed).collect());
}

/// Looks at what is on the screen without the model's picture, for the history.
pub fn watch() {
    let s = state();
    if s.is_loading() {
        return;
    }
    let sight = Sight::now();
    // An animation is missing until all of it is there: one of its frames stands for it, and how many are left.
    let mut animations: HashMap<u32, (usize, usize)> = HashMap::new();
    for (i, m) in s.making.iter().enumerate().filter(|(_, m)| m.kind == Kind::AnimatedScenery) {
        let now = m.now();
        let (left, stands) = animations.entry(now.set).or_insert((0, i));
        *left += 1;
        if now.past.missed.is_some() {
            *stands = i;
        }
    }
    for (i, m) in s.making.iter().enumerate() {
        let mut now = m.now();
        let animation = if m.kind == Kind::AnimatedScenery { animations.get(&now.set) } else { None };
        if let Some(covers) = m.missing(&now, sight) {
            if animation.is_none_or(|(_, stands)| *stands == i) {
                m.miss(&mut now, covers, animation.map_or(0, |a| a.0));
            }
        } else if now.past.missed.is_none() && now.location == sight.location && sight.view.is_some() && on_a_map(m.kind) {
            // Of this map, but out of view: planned as what it is now.
            now.past.planned = m.place(&now, sight).filter(|p| !p.0.is_urgent()).or(now.past.planned);
        }
    }
}

/// The loading screen goes though not all that is needed now is there.
pub fn waited_in_vain() {
    let sight = Sight::now();
    for m in &state().making {
        let mut now = m.now();
        now.past.in_vain = now.location == sight.location && m.place(&now, sight).is_some_and(|p| p.0.is_urgent());
    }
}

/// How many pictures the location shows at once still miss something, `need` or more important.
pub fn missing(need: Need) -> usize {
    let sight = Sight::now();
    let misses = |m: &Arc<Making>| {
        let now = m.now();
        now.location == sight.location && now.left.iter().chain(&now.open).any(|&tile| m.rank(&now, tile, sight).need <= need)
    };
    ASKED.load(Ordering::Relaxed) + state().making.iter().filter(|m| misses(m)).count()
}

/// The plan of what comes soon is made anew: what the last one asked for and nothing else does goes, unless it was begun.
pub fn plan_anew() {
    let location = LOCATION.load(Ordering::Relaxed);
    state().making.retain(|m| {
        let mut now = m.now();
        now.ahead = None;
        now.wanted.retain(|w| !matches!(w, Wanted::Kept(Some(_))) );
        let small = matches!(m.kind, Kind::Portraits | Kind::Interface | Kind::ItemIcons);
        small || now.location == location || now.started.is_some() || now.wanted.iter().any(Wanted::is_shown)
    });
}

/// A loading screen appears: everything queued or being made waits.
pub fn loading_begins() {
    let Some(settings) = super::settings().filter(|_| !every_picture::runs()) else { return };
    super::from_launch::over();
    new_location();
    let mut s = state();
    s.loading = Some(Instant::now() + LOADING + settings.loading_wait);
    super::log(|| {
        let begun = s.making.iter().filter(|m| m.now().started.is_some()).count();
        format!("a loading screen: {} pictures wait, {begun} of them begun", s.making.len())
    });
}

/// The location is shown, or about to be: what waited goes on after its pictures.
pub fn loading_ends() {
    if state().loading.take().is_some() {
        CHANGED.notify_all();
        *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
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
    let (Some(settings), true, Some(uploader)) = (super::settings(), super::model_is_there(), Uploader::new()) else {
        // Nothing waits for them.
        for _ in asked {
            ASKED.fetch_sub(1, Ordering::Relaxed);
        }
        return;
    };
    // The last map's key: every frame of its animated scenery needs it.
    let mut picture: (Weak<Vec<u32>>, u64) = (Weak::new(), 0);
    for asked in asked {
        look_one_up(asked, settings, &uploader, &mut picture);
        ASKED.fetch_sub(1, Ordering::Relaxed);
    }
}

fn look_one_up(Asked { kind, name, source, wanted, set, ahead }: Asked, settings: &Settings, uploader: &Uploader, picture: &mut (Weak<Vec<u32>>, u64)) {
    if picture.0.upgrade().is_none_or(|p| !Arc::ptr_eq(&p, &source.picture)) {
        *picture = (Arc::downgrade(&source.picture), cache::key(&source.picture));
    }
    let key = match &source.part {
        Some((at, _, colours)) => cache::part_key(picture.1, *at, colours),
        None => picture.1,
    };
    let stem = cache::stem(&name, source.asked(), key);
    let file = settings.kept_or_same(kind, &stem);
    let there = match &wanted {
        Wanted::Shown(_) => hand_out(uploader, &file, &source, kind, std::slice::from_ref(&wanted), true),
        Wanted::Kept(_) => file.exists(),
    };
    if there {
        return;
    }
    let is_drawn = matches!(wanted, Wanted::Shown(_)) && ahead.is_none();
    if matches!(wanted, Wanted::Shown(_)) && !may_begin(settings) {
        if history::on() {
            let line = Line {
                event: Event::Missed,
                here: soon::here(),
                kind,
                stem,
                planned: None,
                reason: "not made while playing (setting)",
                missing: None,
                in_location: None,
                asked: Duration::ZERO,
                begun: None,
                tiles: (0, Tiles::new(&source).count()),
                given_back: (0, String::new()),
                end: "-",
                notes: Vec::new(),
            };
            history::write(vec![line]);
        }
        return;
    }
    let location = if ahead.is_none() { LOCATION.load(Ordering::Relaxed) } else { u32::MAX };
    let mut s = state();
    if let Some(making) = s.making.iter().find(|m| m.file == file) {
        if let (Wanted::Shown(slot), Some(partly)) = (&wanted, making.partly.get()) {
            slot.upgrade().inspect(|slot| slot.grows(partly));
        }
        let mut now = making.now();
        now.wanted.push(wanted);
        if ahead.is_none() {
            // A set is shown by whoever asks for it now: an animation begun as the location was loaded goes on under its new number.
            if set > 0 && now.set == OPEN.load(Ordering::Relaxed) {
                OPEN.store(set, Ordering::Relaxed);
            }
            (now.location, now.set) = (location, set);
        } else {
            now.ahead = ahead;
            // Not if the location had asked for it before.
            now.past.planned = making.place(&now, Sight::now()).filter(|p| !p.0.is_urgent()).or(now.past.planned);
        }
        if is_drawn && history::on() && !s.is_loading() && !on_a_map(kind) {
            making.miss(&mut now, making.tiles.covers(0), 0);
        }
        drop(now);
        CHANGED.notify_all();
        return;
    }
    let tiles = Tiles::new(&source);
    if tiles.count() == 0 {
        return;
    }
    let keys = if settings.reuse && on_a_map(kind) { tiles.keys(&source, picture.1) } else { Vec::new() };
    let past = Past { asked: Instant::now(), planned: None, given_back: (0, String::new()), in_vain: false, damaged: history::was_damaged(&file), missed: None };
    let now = Mutex::new(Now { location, set, ahead, left: (0..tiles.count()).collect(), open: Vec::new(), started: None, wanted: vec![wanted], past });
    let making = Making { kind, name, stem, tiles, keys, source, file, now, partly: OnceLock::new() };
    if history::on() {
        let mut now = making.now();
        if ahead.is_some() {
            now.past.planned = making.place(&now, Sight::now());
        } else if is_drawn && !s.is_loading() && !on_a_map(kind) {
            making.miss(&mut now, making.tiles.covers(0), 0);
        }
    }
    s.making.push(Arc::new(making));
    if !s.running {
        s.running = true;
        spawn("finer pictures queue", run);
    }
    drop(s);
    CHANGED.notify_all();
}

/// Whether its place is on a location's map.
fn on_a_map(kind: Kind) -> bool {
    matches!(kind, Kind::Backgrounds | Kind::AnimatedScenery)
}

/// The history's lines for one that is made and kept. `goes_on`: other frames of its animation aren't, so it is still missing.
fn stored(making: &Making, now: &mut Now, goes_on: bool) -> Vec<Line> {
    // Its last look was a moment ago.
    if let Some(missed) = now.past.missed.as_mut().filter(|m| m.looked.elapsed() < LOOK) {
        missed.missing += missed.looked.elapsed();
    }
    let here = now.location == LOCATION.load(Ordering::Relaxed);
    let reason = if now.past.missed.is_some() { "missed" } else if here || now.wanted.iter().any(Wanted::is_shown) { "needed" } else { "ahead" };
    let name = soon::here();
    let planned = now.past.planned.or_else(|| history::planned(&name, making.kind, making.tiles.covers(0)).filter(|_| here));
    let stored = making.line(now, Event::Stored, name, planned, reason, now.past.asked.elapsed(), now.started.map(|t| t.elapsed()));
    let missed = if goes_on { None } else { making.missed(now, "it was made") };
    [Some(stored), missed].into_iter().flatten().collect()
}

/// The depths of the map that those `wanted` show.
fn depths_of(wanted: &[Wanted]) -> Option<Arc<GameDepths>> {
    wanted.iter().rev().find_map(|w| match w {
        Wanted::Shown(slot) => slot.upgrade()?.depths(),
        Wanted::Kept(_) => None,
    })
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
    let damaged = || {
        warn(format!("{} is damaged: made again", file.display()));
        let _ = std::fs::remove_file(file);
        history::damaged(file);
        false
    };
    if kind == Kind::Backgrounds {
        let Some(partly) = Partly::new(uploader, source.size, depths_of(wanted), kept) else { return true };
        if cache::strips(&bytes, size, |i, strip| Some(partly.add(uploader, [0, i * ROWS, size.0, strip.len() / size.0], strip))).is_none() {
            return damaged();
        }
        partly.cut(uploader);
        partly.done();
        let partly = Arc::new(partly);
        slots.iter().for_each(|slot| slot.grows(&partly));
        return true;
    }
    // Only scenery is never drawn much smaller than it is.
    let levels = kind != Kind::AnimatedScenery;
    let Some(upload) = uploader.begin(size, levels) else {
        warn(format!("no texture of {}x{}", size.0, size.1));
        return true;
    };
    let read = cache::strips(&bytes, size, |i, strip| upload.rows(i * ROWS, strip)).is_some();
    if !read {
        return damaged();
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
        let works = AtomicBool::new(true);
        // Two results at most wait to be put together.
        let (send, results) = mpsc::sync_channel(2);
        std::thread::scope(|s| {
            let (network, works) = (&network, &works);
            s.spawn(move || {
                lower_priority();
                if let Err(e) = work(network, settings, send) {
                    warn(format!("the worker stopped: {e}"));
                }
                works.store(false, Ordering::Relaxed);
            });
            if settings.log {
                s.spawn(move || {
                    while works.load(Ordering::Relaxed) {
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
        s.results.clear();
        if s.making.is_empty() {
            s.running = false;
            return;
        }
    }
}

/// Whether pictures are being made.
pub fn is_working() -> bool {
    super::settings().is_some_and(may_begin) && !state().making.is_empty()
}

/// Whether a picture may be begun now: while the game is played only if the player lets it.
fn may_begin(settings: &Settings) -> bool {
    settings.while_playing || headroom::is_free() || headroom::in_video()
}

/// Forgets a location's pictures not begun, if they may no longer be.
pub fn forget() {
    if super::settings().is_some_and(|s| !may_begin(s)) {
        state().making.retain(|m| Some(m.now()).is_some_and(|now| now.started.is_some() || now.ahead.is_some()));
    }
}

/// The next tile. None when there was none for `IDLE`.
fn take(settings: &Settings) -> Option<Taken> {
    let mut s = state();
    let mut since = Instant::now();
    loop {
        let begin = may_begin(settings);
        let left = s.making.iter().any(|m| m.waits(begin, Sight::now()).is_some());
        if let Some((rank, tile, making)) = s.first(begin, Sight::now()) {
            let mut now = making.now();
            now.left.retain(|t| *t != tile);
            now.open.push(tile);
            if making.kind == Kind::AnimatedScenery {
                OPEN.store(now.set, Ordering::Relaxed);
            }
            if now.started.is_none() {
                now.started = Some(Instant::now());
                super::log(|| format!("begins {:?} {}, {:?} {}{}", making.kind, making.name, rank.need, rank.order, if rank.set > 0 { format!(", animation {}", rank.set) } else { String::new() }));
            }
            drop(now);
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

/// The worker: makes tiles on the GPU until there are no more.
fn work(network: &Network, settings: &Settings, send: mpsc::SyncSender<Done>) -> Result<(), String> {
    let mut engine = gpu::Gpu::new(&crate::platform::mac::display::metal()?.device, network, settings.full)?;
    let mut frame = 0;
    // What the turns before left over, or took too much: milliseconds.
    let mut over = 0.0;
    'tiles: while let Some(taken) = take(settings) {
        let (making, tile) = (&taken.making, taken.tile);
        let before = state().made_before(making, tile);
        if let Some(fine) = before {
            let reused = REUSED.fetch_add(1, Ordering::Relaxed) + 1;
            super::log(|| format!("{:?} {}: a tile made before, {reused} in all", making.kind, making.stem));
            state().hold(making, tile, &fine);
            if send.send(Done { making: making.clone(), tile, fine }).is_err() {
                break;
            }
            continue;
        }
        engine.begin(&making.tiles.cut(&making.source, tile), making.tiles.side)?;
        while !engine.finished() {
            let (room, until) = headroom::gpu_turn(&mut frame);
            // Room too short for a step adds up over the frames.
            let mut left = room + f64::min(over, engine.next());
            while !engine.finished() && left >= engine.next() && Instant::now() < until {
                if taken.gives_way(settings) {
                    taken.give_back(settings);
                    continue 'tiles;
                }
                let took = objc2::rc::autoreleasepool(|_| {
                    // No longer than the turn lasts, but for a single step.
                    let time = until.saturating_duration_since(Instant::now()).as_secs_f64() * 1e3;
                    engine.advance(left.min(headroom::slice()).min(time))
                })?;
                left -= took;
                GPU_MICROSECONDS.fetch_add((took * 1e3) as u32, Ordering::Relaxed);
            }
            over = left.clamp(-room, engine.next());
        }
        let fine = Arc::new(engine.result());
        state().hold(making, tile, &fine);
        if send.send(Done { making: making.clone(), tile, fine }).is_err() {
            break;
        }
    }
    Ok(())
}

/// Another frame still to be made of the animation of `making`, to stand for it from now on.
fn next_frame(making: &Making) -> Option<Arc<Making>> {
    let set = making.now().set;
    let s = state();
    s.making.iter().find(|m| making.kind == Kind::AnimatedScenery && m.kind == making.kind && m.stem != making.stem && m.now().set == set).cloned()
}

/// Puts the results together, writes each finished picture and hands it out, until the workers are gone.
fn put_together(results: mpsc::Receiver<Done>, uploader: &Uploader, settings: &Settings) {
    struct Part {
        making: Arc<Making>,
        assembly: Assembly,
        strips: Vec<Vec<u8>>,
        /// The tiles made.
        made: usize,
    }
    let mut parts: Vec<Part> = Vec::new();
    for Done { making, tile, fine } in results {
        TILES_DONE.fetch_add(1, Ordering::Relaxed);
        let (w, h) = making.tiles.fine();
        let at = parts.iter().position(|p| Arc::ptr_eq(&p.making, &making)).unwrap_or_else(|| {
            let mut strips = vec![Vec::new(); cache::count(h)];
            let assembly = Assembly::new(&making.tiles, |i, strip| strips[i] = cache::pack_strip(w, &strip));
            parts.push(Part { assembly, strips, made: 0, making: making.clone() });
            parts.len() - 1
        });
        let part = &mut parts[at];
        // Shown from its first tile on where it is needed now; begun ahead of that, with all there is by then.
        if making.kind == Kind::Backgrounds && making.partly.get().is_none() && making.now().location == LOCATION.load(Ordering::Relaxed)
            && let Some(partly) = Partly::new(uploader, making.source.size, depths_of(&making.now().wanted), false)
        {
            part.assembly.each_whole(&making.tiles, &part.strips, |rect, colours| partly.add(uploader, rect, colours));
            let _ = making.partly.set(Arc::new(partly));
        }
        let partly = making.partly.get();
        let strips = &mut part.strips;
        let shown = |rect, colours: &[u32]| {
            if let Some(partly) = partly {
                partly.add(uploader, rect, colours);
            }
        };
        part.assembly.add(&making.tiles, tile, &fine, partly.is_some(), shown, |i, mut strip| {
            // Some are drawn added to what is under them: there noise in the black would show as a box.
            if making.kind == Kind::Textures {
                making.tiles.keep_black(&making.source, i, &mut strip);
            }
            strips[i] = cache::pack_strip(w, &strip);
        });
        partly.inspect(|partly| partly.cut(uploader));
        {
            let mut now = making.now();
            now.open.retain(|t| *t != tile);
            if let Some(partly) = partly {
                now.wanted.iter().for_each(|w| if let Wanted::Shown(slot) = w { slot.upgrade().inspect(|s| s.grows(partly)); });
            }
        }
        part.made += 1;
        if part.made < making.tiles.count() {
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
        super::progress::made(making.kind, &making.stem);
        let next = if history::on() { next_frame(&making) } else { None };
        let (wanted, started, lines, missed) = {
            let mut now = making.now();
            let lines = if history::on() { stored(&making, &mut now, next.is_some()) } else { Vec::new() };
            (std::mem::take(&mut now.wanted), now.started, lines, now.past.missed.take())
        };
        if let (Some(next), Some(missed)) = (next, missed) {
            next.now().past.missed.get_or_insert(missed);
        }
        history::write(lines);
        match making.partly.get() {
            Some(partly) => partly.done(),
            None => _ = hand_out(uploader, &making.file, &making.source, making.kind, &wanted, false),
        }
        drop(wanted);
        if settings.log || making.kind == Kind::Backgrounds {
            let took = started.map_or(0.0, |t| t.elapsed().as_secs_f64());
            let (w, h) = making.source.asked();
            eprintln!("gorky17: finer {:?} {} {w}x{h} made by {:?} in {took:.1} s: {} tiles of {}", making.kind, making.name, settings.model, part.made, making.tiles.side);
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
        "gorky17: finer pictures: {:.0} fps of {:.0}, {} late; the game's thread {:.1} ms, the GPU done after {:.1} at most, {} times too late; given: {:.1} ms a frame of the GPU; used: {:.0} ms of the GPU; {done} tiles done, {tiles} left of {pictures} pictures",
        s.frames as f64 / start.elapsed().as_secs_f64(),
        1e3 / s.period,
        s.late,
        s.work,
        s.finished,
        s.gpu_late,
        s.room,
        GPU_MICROSECONDS.swap(0, Ordering::Relaxed) as f64 / 1e3,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_seen_comes_first() {
        let sight = Sight { location: 2, view: Some([0, 0, 640, 480]), open: 0 };
        let now = |location, ahead| Now { location, set: 0, ahead, left: Vec::new(), open: Vec::new(), started: None, wanted: Vec::new(), past: Past { asked: Instant::now(), planned: None, given_back: (0, String::new()), in_vain: false, damaged: false, missed: None } };
        let need = |kind, covers, now: Now| rank(kind, covers, None, &now, sight).need;
        let (seen, away) = ([600, 100, 700, 200], [900, 100, 1000, 200]);
        let room = |near| Some(Ahead { need: Need::Nearby, order: 3, near });
        assert_eq!(need(Kind::Backgrounds, seen, now(2, None)), Need::Seen);
        assert_eq!(need(Kind::Backgrounds, away, now(2, None)), Need::Map);
        assert_eq!(need(Kind::AnimatedScenery, away, now(2, None)), Need::Animations);
        // The location left before, unless the plan has it.
        assert_eq!(need(Kind::Backgrounds, seen, now(1, None)), Need::Left);
        assert_eq!(need(Kind::Backgrounds, seen, now(1, room(None))), Need::Nearby);
        assert_eq!(need(Kind::Backgrounds, away, now(1, room(Some(seen)))), Need::Next);
        // The heroes' portraits before the others, and those before what lies ahead.
        assert_eq!(need(Kind::Portraits, seen, now(2, None)), Need::Portraits);
        assert_eq!(need(Kind::Portraits, seen, now(u32::MAX, None)), Need::Small);
        assert_eq!(need(Kind::ItemIcons, seen, now(u32::MAX, None)), Need::OtherIcons);
        assert_eq!(need(Kind::AnimatedScenery, seen, now(2, None)), Need::Moving);
        assert!(Need::Seen < Need::Models && Need::Models < Need::Moving && Need::Interface < Need::ItemIcons && Need::ItemIcons.is_urgent() && !Need::Small.is_urgent() && Need::Small < Need::Nearby);
    }
    #[test]
    fn one_animation_after_the_other() {
        let now = |set| Now { location: 2, set, ahead: None, left: Vec::new(), open: Vec::new(), started: None, wanted: Vec::new(), past: Past { asked: Instant::now(), planned: None, given_back: (0, String::new()), in_vain: false, damaged: false, missed: None } };
        let place = |set, corner: [i32; 2], open| {
            let covers = [corner[0], corner[1], corner[0] + 60, corner[1] + 60];
            rank(Kind::AnimatedScenery, covers, Some(corner), &now(set), Sight { location: 2, view: Some([0, 0, 640, 480]), open })
        };
        let (near, far, away) = ([330, 200], [20, 20], [900, 100]);
        // The nearest to the middle first, but not before the one begun, unless that is out of view.
        assert!(place(5, near, 0) < place(1, far, 0) && place(1, far, 1) < place(5, near, 1));
        assert!(place(5, near, 3) < place(3, away, 3) && place(3, away, 3) < place(4, away, 3));
    }
}
