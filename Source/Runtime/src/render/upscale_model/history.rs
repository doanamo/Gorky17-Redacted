//! What the cache was given, and what was on the screen before its finer picture was there, and why: a file to judge the order by
//! (queue.rs, soon.rs), `Saves/Logs/UpscalerCache.txt`. One line each, its columns (`COLUMNS`) parted by tabs.
//!
//! - **stored**: a picture was made and kept. `reason`: made ahead of its need, needed, or missed (it was missing on the screen).
//! - **missed**: a picture was drawn without its finer one: one line for each visit to a location, written once it is there, or
//!   the location is left. An animation counts as one, missing until its last frame is made. `planned as` is its place in the order before it was needed, `reason` how far it had come by then.
//!
//! What is found in the cache is not written, so the file stops growing once all is kept. What can never be kept must not
//! make it grow either: the same picture is told as missed no more than `MOST` times without being stored between, and
//! pictures the list of all doesn't know (they may have other colours each time) count as the same by their size and location.
//!
//! **Only the player's own runs write it** (`is_written_by`), or one with `--log-upscaler-cache`.

use super::queue::Need;
use super::{Kind, headroom, queue, settings};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

const COLUMNS: [&str; 21] = [
    "time", "seconds played", "event", "here", "belongs to", "kind", "asset", "model", "planned as", "reason", "seconds missing", "seconds in the location",
    "seconds since asked for", "seconds since begun", "tiles", "given back", "frames a second", "GPU ms a frame", "end", "notes",
    "held back",
];
const MOST: u32 = 3;
/// How often the screen is looked at.
const EVERY: Duration = Duration::from_millis(250);

static FILE: OnceLock<PathBuf> = OnceLock::new();
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

#[derive(Default)]
struct State {
    /// How often each was told: read from the file at the first line written.
    told: Option<Told>,
    /// The location each picture of the list belongs to, by its name. None: no list yet.
    list: Option<HashMap<String, String>>,
    /// As what the pictures of each location were planned.
    plan: HashMap<String, Vec<Planned>>,
    /// The frames so far, when, and the frames a second between that and the time before.
    frames: Option<(u64, Instant)>,
    rate: f64,
    started: Option<Instant>,
    /// The files found damaged.
    damaged: HashSet<PathBuf>,
}

/// A place in a plan (soon.rs).
pub struct Planned {
    pub kinds: &'static [Kind],
    pub need: Need,
    pub order: u32,
    pub near: Option<[i32; 4]>,
}

/// A picture's story as one line tells it.
pub struct Line {
    pub event: Event,
    /// The location it happened in.
    pub here: String,
    pub kind: Kind,
    pub stem: String,
    pub planned: Option<(Need, u32)>,
    pub reason: &'static str,
    pub missing: Option<Duration>,
    pub in_location: Option<Duration>,
    pub asked: Duration,
    pub begun: Option<Duration>,
    /// Done, of all.
    pub tiles: (usize, usize),
    pub given_back: (u32, String),
    pub end: &'static str,
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    Stored,
    Missed,
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether a run with the command line `args` writes it: the player's own, in a window and with the player's saves and settings, from
/// a checkout of the project: a worktree too, whose Saves/ is a link to the main one's. A released game has no use for it.
pub fn is_written_by(args: &[String], in_checkout: bool) -> bool {
    let has = |switch: &str| args.iter().any(|a| a == switch);
    let tests = ["--background", "--saves", "--settings", "--no-settings", "--replay", "--deterministic", "--input"];
    has("--log-upscaler-cache") || in_checkout && !tests.into_iter().any(has)
}

/// At the start of a run that writes it.
pub fn start(file: PathBuf) {
    if FILE.set(file).is_err() {
        return;
    }
    state().started = Some(Instant::now());
    queue::spawn("upscaler history", || {
        loop {
            std::thread::sleep(EVERY);
            let frames = headroom::frames();
            let mut s = state();
            match s.frames {
                Some((_, at)) if at.elapsed() < Duration::from_secs(1) => {}
                last => {
                    s.rate = last.map_or(0.0, |(n, at)| (frames - n) as f64 / at.elapsed().as_secs_f64());
                    s.frames = Some((frames, Instant::now()));
                }
            }
            drop(s);
            queue::watch();
        }
    });
}

pub fn on() -> bool {
    FILE.get().is_some()
}

/// A kept file is damaged, and is removed.
pub fn damaged(file: &Path) {
    if on() {
        state().damaged.insert(file.to_path_buf());
    }
}

pub fn was_damaged(file: &Path) -> bool {
    on() && state().damaged.remove(file)
}

/// The list of all pictures: each one's name and location.
pub fn list(pictures: impl Iterator<Item = (String, String)>) {
    if on() {
        state().list = Some(pictures.collect());
    }
}

/// A new plan, made in `here`. That location's own place in it is the one it had before the party came.
pub fn plan(here: &str, goals: impl Iterator<Item = (String, Planned)>) {
    if !on() {
        return;
    }
    let mut s = state();
    let kept = s.plan.remove(here);
    s.plan.clear();
    for (location, planned) in goals {
        s.plan.entry(location).or_default().push(planned);
    }
    if let Some(kept) = kept {
        s.plan.insert(here.into(), kept);
    }
}

/// As what a picture of `here` that covers `covers` of its map was planned before.
pub fn planned(here: &str, kind: Kind, covers: [i32; 4]) -> Option<(Need, u32)> {
    let s = state();
    let fits = |p: &&Planned| p.kinds.contains(&kind) && p.near.is_none_or(|near| queue::meet(near, covers));
    s.plan.get(here)?.iter().find(fits).map(|p| (p.need, p.order))
}

/// Writes the lines there is still something to learn from.
pub fn write(lines: Vec<Line>) {
    write_with(state(), lines);
}

/// The same as the program ends, when another thread may have been stopped at it.
pub fn write_last(lines: Vec<Line>) {
    if let Ok(s) = STATE.try_lock() {
        write_with(s, lines);
    }
}

fn write_with(mut s: MutexGuard<State>, lines: Vec<Line>) {
    let (Some(file), Some(settings), false) = (FILE.get(), settings(), lines.is_empty()) else { return };
    let way = settings.way();
    let model = format!("{} {}", way.model, way.precision);
    let header = COLUMNS.join("\t");
    let mut text = String::new();
    let mut told = s.told.take().unwrap_or_else(|| {
        let before = std::fs::read_to_string(file).unwrap_or_default();
        // A file with other columns goes on with these.
        if !before.is_empty() && !before.lines().any(|l| l == header) {
            text = format!("{header}\n");
        }
        Told::read(&before)
    });
    let nothing = text.len();
    for line in lines {
        let belongs = match &s.list {
            None => "?",
            Some(list) => list.get(&line.stem).map_or(UNLISTED, |l| if l.is_empty() { "all" } else { l }),
        };
        if !told.is_new(line.event == Event::Stored, &line.here, belongs, &line.stem, &model) {
            continue;
        }
        let mut notes = line.notes;
        let others = settings::upscaler::MODELS.iter().flat_map(|m| ["half", "full"].map(|p| (m.name, p))).filter(|o| *o != (way.model, way.precision));
        if line.event == Event::Missed && others.into_iter().any(|(m, p)| settings::upscaler::file(&settings.cache, line.kind, &line.stem, m, p).exists()) {
            notes.push("kept by another model or precision".into());
        }
        let seconds = |d: Option<Duration>| d.map_or("-".into(), |d| format!("{:.1}", d.as_secs_f64()));
        let columns: [String; COLUMNS.len()] = [
            time(),
            seconds(s.started.map(|t| t.elapsed())),
            if line.event == Event::Stored { STORED } else { MISSED }.into(),
            line.here,
            belongs.into(),
            format!("{:?}", line.kind),
            line.stem,
            model.clone(),
            line.planned.map_or("-".into(), |(need, order)| format!("{need:?} {order}")),
            line.reason.into(),
            seconds(line.missing),
            seconds(line.in_location),
            seconds(Some(line.asked)),
            seconds(line.begun),
            format!("{} of {}", line.tiles.0, line.tiles.1),
            if line.given_back.0 > 0 { format!("{}, last for {}", line.given_back.0, line.given_back.1) } else { "-".into() },
            format!("{:.0} of {:.0}", s.rate, headroom::rate()),
            format!("{:.1}", headroom::turn()),
            line.end.into(),
            if notes.is_empty() { "-".into() } else { notes.join(", ") },
            headroom::held_back(),
        ];
        text += &columns.join("\t");
        text.push('\n');
    }
    s.told = Some(told);
    if text.len() == nothing {
        return;
    }
    let written = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| {
        let mut out = std::fs::File::options().create(true).append(true).open(file)?;
        if out.metadata()?.len() == 0 {
            writeln!(out, "{header}")?;
        }
        out.write_all(text.as_bytes())
    });
    if let Err(e) = written {
        super::warn(format!("{}: {e}", file.display()));
    }
}

fn time() -> String {
    let d = crate::platform::clock::mac_local_time();
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", d.year, d.month, d.day, d.hour, d.minute, d.second)
}

const STORED: &str = "stored";
const MISSED: &str = "missed";
/// `belongs to` of a picture that isn't in the list.
const UNLISTED: &str = "unlisted";

/// How often each picture was missed since it was stored, and each unlisted one stored.
#[derive(Default)]
struct Told(HashMap<(bool, String), u32>);

impl Told {
    fn read(text: &str) -> Told {
        let mut told = Told::default();
        for line in text.lines() {
            let c: Vec<&str> = line.split('\t').collect();
            if c.len() > 7 && [STORED, MISSED].contains(&c[2]) {
                told.is_new(c[2] == STORED, c[3], c[4], c[6], c[7]);
            }
        }
        told
    }

    /// Whether there is something new in telling this, which counts it.
    fn is_new(&mut self, stored: bool, here: &str, belongs: &str, stem: &str, model: &str) -> bool {
        let listed = belongs != UNLISTED;
        // The key of its colours is the last part of a name.
        let id = if listed { format!("{stem} {model}") } else { format!("{} {here} {model}", stem.rsplit_once('-').map_or(stem, |s| s.0)) };
        if stored && listed {
            self.0.remove(&(false, id));
            return true;
        }
        let count = self.0.entry((stored, id)).or_default();
        *count += 1;
        *count <= MOST
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stops_growing() {
        let mut told = Told::default();
        let mut tell = |stored, belongs: &str, stem: &str| told.is_new(stored, "01_port", belongs, stem, "nomos half");
        // One never kept is told a few times, one kept in between again.
        assert_eq!([0; 5].map(|_| tell(false, "01_port", "frame-9x9-a")), [true, true, true, false, false]);
        assert!(tell(true, "01_port", "frame-9x9-a") && tell(false, "01_port", "frame-9x9-a"));
        // Unlisted ones whose colours change each time are one.
        let changing = |i: usize| format!("texture-64x64-{i}");
        assert_eq!([0, 1, 2, 3].map(|i| tell(true, UNLISTED, &changing(i))), [true, true, true, false]);
        assert_eq!([0, 1, 2, 3].map(|i| tell(false, UNLISTED, &changing(i))), [true, true, true, false]);
        assert!(tell(false, UNLISTED, "texture-32x64-0"));
    }

    #[test]
    fn only_the_players_runs_write_it() {
        let writes = |line: &str, checkout| is_written_by(&line.split_whitespace().map(String::from).collect::<Vec<_>>(), checkout);
        assert!(writes("--fullscreen --ai-upscaler nomos", true) && !writes("--ai-upscaler nomos", false));
        assert!(!writes("--background", true) && !writes("--saves Build/Saves", true) && !writes("--replay x", true));
        assert!(writes("--background --saves Build/Saves --log-upscaler-cache", false));
    }

    #[test]
    fn what_was_told_is_read_again() {
        let line = |event: &str, stem: &str| {
            let mut c = ["-"; COLUMNS.len()];
            (c[2], c[3], c[4], c[6], c[7]) = (event, "01_port", "01_port", stem, "span half");
            c.join("\t")
        };
        let mut told = Told::read(&[COLUMNS.join("\t"), line(MISSED, "a-1x1-1"), line(MISSED, "a-1x1-1"), line(MISSED, "a-1x1-1"), line(MISSED, "b-1x1-1")].join("\n"));
        assert!(!told.is_new(false, "01_port", "01_port", "a-1x1-1", "span half"));
        assert!(told.is_new(false, "01_port", "01_port", "a-1x1-1", "nomos half"));
        assert!(told.is_new(false, "01_port", "01_port", "b-1x1-1", "span half"));
    }
}
