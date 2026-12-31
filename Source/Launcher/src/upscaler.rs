//! The neural upscaler's cache as the Upscaler tab shows it: how many of the game's pictures are made and how large they are on disk,
//! and the game's hidden runs that list or make them all (the runtime's `--neural-upscaler-cache`). A run ends with the launcher:
//! it reads its standard input until that ends. What it made by then is kept, so another goes on from there.

use crate::game;
use settings::upscaler::{Count, List, Way};
use settings::{Document, upscaler};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How often the pictures are counted again while a run makes them.
const COUNTED: Duration = Duration::from_secs(1);
/// For how many seconds of work the estimate counts beside a run's own pace, which is uneven at first: the game is still
/// going through its locations then.
const TRUST: f64 = 20.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Task {
    List,
    Fill,
}

/// A hidden run of the game.
struct Run {
    task: Task,
    child: Child,
    lines: mpsc::Receiver<String>,
    /// The part of the locations gone through.
    listed: f32,
    /// When a count last said that nothing was made in it yet, and the time that count said was left:
    /// the game's own start is no part of the pace.
    from: Option<(Instant, f64)>,
}

/// What was counted last, and for what.
struct Counted {
    of: String,
    at: Instant,
    counts: Option<[Count; settings::upscaler::Kind::ALL.len()]>,
    /// The cache's bytes, and those of pictures made another way.
    size: (u64, u64),
}

pub struct Upscaler {
    pub cache: PathBuf,
    run: Option<Run>,
    counted: Option<Counted>,
    /// A list was asked for already: one that fails isn't tried again by itself.
    listed: bool,
}

impl Drop for Upscaler {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Upscaler {
    pub fn new(root: &Path) -> Upscaler {
        Upscaler { cache: upscaler::folder(&root.join("Saves")), run: None, counted: None, listed: false }
    }

    /// Every kind's count for the settings in `document`, none while there is no list for them, and the cache's size
    /// in bytes: all of it, and what was made with another model or precision.
    pub fn counts(&mut self, document: &Document, game: &Path) -> (Option<[Count; settings::upscaler::Kind::ALL.len()]>, (u64, u64)) {
        let on = |setting: &str| document.get(setting) == "true";
        let [model, precision] = ["neural-upscaler-model", "neural-upscaler-precision"].map(|s| document.get(s));
        let made_from = upscaler::made_from(game, on);
        let remade = upscaler::REMADE.map(on);
        let of = format!("{model} {precision} {remade:?} {} {made_from}", on(upscaler::REUSE));
        let stale = self.counted.as_ref().is_none_or(|c| c.of != of || self.run.is_some() && c.at.elapsed() > COUNTED);
        if stale {
            let list = List::read(&self.cache).filter(|l| l.of == made_from);
            let way = Way { model: &model, precision: &precision };
            let counts = list.map(|list| upscaler::count(&self.cache, &list, way, on));
            self.counted = Some(Counted { of, at: Instant::now(), counts, size: upscaler::size(&self.cache, way) });
        }
        self.counted.as_ref().map_or((None, (0, 0)), |c| (c.counts, c.size))
    }

    /// The pictures are counted again at the next look: the game may have made some.
    pub fn refresh(&mut self) {
        self.counted = None;
    }

    pub fn task(&self) -> Option<Task> {
        self.run.as_ref().map(|r| r.task)
    }

    /// Whether the list should be made now, once.
    pub fn wants_list(&mut self) -> bool {
        self.run.is_none() && !std::mem::replace(&mut self.listed, true)
    }

    /// Starts a run of the game's `program` from `root`, its settings the player's own or those in `trial`.
    pub fn start(&mut self, task: Task, program: &Path, root: &Path, trial: Option<&Path>) -> Result<(), String> {
        self.stop();
        if !program.exists() {
            return Err(format!("{} is missing: build the game first (Source/Build.sh)", program.display()));
        }
        let logs = root.join("Saves/Logs");
        let log = std::fs::create_dir_all(&logs).and_then(|_| std::fs::File::create(logs.join("Upscaler.txt")));
        let mut command = Command::new(program);
        command.current_dir(root).args(["--neural-upscaler-cache", if task == Task::List { "list" } else { "fill" }, "--quit-with-input"]);
        if let Some(trial) = trial {
            command.arg("--settings").arg(trial);
        }
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(log.map_or_else(|_| Stdio::null(), Stdio::from));
        let mut child = command.spawn().map_err(|e| format!("{}: {e}", program.display()))?;
        let (send, lines) = mpsc::channel();
        if let Some(out) = child.stdout.take() {
            std::thread::spawn(move || read_lines(out, |line| send.send(line).is_ok()));
        }
        self.run = Some(Run { task, child, lines, listed: 0.0, from: None });
        Ok(())
    }

    /// Ends the run; what it made is kept.
    pub fn stop(&mut self) {
        if let Some(mut run) = self.run.take() {
            let _ = run.child.kill();
            let _ = run.child.wait();
        }
        self.counted = None;
    }

    /// Takes in how far the run is; once it has ended, its task and what went wrong, if anything.
    pub fn poll(&mut self) -> Option<(Task, Result<(), String>)> {
        let run = self.run.as_mut()?;
        while let Ok(line) = run.lines.try_recv() {
            run.listed = listed(&line).unwrap_or(run.listed);
        }
        let ended = run.child.try_wait().ok()??;
        let task = run.task;
        self.run = None;
        self.counted = None;
        Some((task, if ended.success() { Ok(()) } else { Err(format!("The game's hidden run {} (Saves/Logs/Upscaler.txt says why).", game::ended_text(ended))) }))
    }

    /// The part of the locations a run has gone through.
    pub fn listed(&self) -> f32 {
        self.run.as_ref().map_or(0.0, |r| r.listed)
    }

    /// The seconds left of a run, `left` being what its count says: by its own pace once that is known.
    pub fn time_left(&mut self, left: f64) -> f64 {
        let Some(run) = &mut self.run else { return left };
        let (from, before) = match run.from {
            Some(from) if left < from.1 => from,
            _ => *run.from.insert((Instant::now(), left)),
        };
        by_pace(before - left, left, from.elapsed())
    }
}

/// The seconds that work estimated at `left` takes, when work estimated at `done` took `took`.
fn by_pace(done: f64, left: f64, took: Duration) -> f64 {
    left * (TRUST + took.as_secs_f64()) / (TRUST + done)
}

fn read_lines(out: impl Read, mut line: impl FnMut(String) -> bool) {
    for text in BufReader::new(out).lines().map_while(Result::ok) {
        if !line(text) {
            break;
        }
    }
}

/// The part a run's line `listed N ALL` tells.
fn listed(line: &str) -> Option<f32> {
    let (done, all) = line.strip_prefix("listed ")?.split_once(' ')?;
    let (done, all) = (done.parse::<f32>().ok()?, all.parse::<f32>().ok()?);
    (all > 0.0).then_some(done / all)
}

/// Bytes as the player reads them: "1.4 GB", "320 MB".
pub fn bytes(n: u64) -> String {
    match n as f64 / 1e6 {
        mb if mb >= 1000.0 => format!("{:.1} GB", mb / 1000.0),
        mb if mb >= 10.0 || n == 0 => format!("{mb:.0} MB"),
        mb => format!("{mb:.1} MB"),
    }
}

/// A time to wait: "about 3 min".
pub fn time(seconds: f64) -> String {
    match seconds {
        s if s < 60.0 => format!("about {} s", (s / 5.0).ceil().max(1.0) * 5.0),
        s if s < 5400.0 => format!("about {} min", (s / 60.0).ceil()),
        s => format!("about {:.1} h", s / 3600.0),
    }
}

/// Done of all, as a part: whole only when nothing is left.
pub fn part(done: usize, all: usize) -> f32 {
    if all == 0 { 0.0 } else { done as f32 / all as f32 }
}

/// A part in percent, never rounded up to 100.
pub fn percent(done: usize, all: usize) -> String {
    format!("{}%", if all == 0 { 0 } else { done * 100 / all })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_how_far_it_is() {
        assert_eq!(listed("listed 5 10"), Some(0.5));
        assert_eq!((listed("listed 0 0"), listed("done"), listed("listed x 3")), (None, None, None));
        assert_eq!((percent(1260, 1261), percent(3, 3), percent(0, 0)), ("99%".into(), "100%".into(), "0%".into()));
        assert_eq!((time(3.0), time(61.0), time(7200.0)), ("about 5 s".into(), "about 2 min".into(), "about 2.0 h".into()));
        assert_eq!((bytes(0), bytes(4_200_000), bytes(1_400_000_000)), ("0 MB".into(), "4.2 MB".into(), "1.4 GB".into()));
        assert_eq!(by_pace(0.0, 30.0, Duration::ZERO), 30.0, "nothing known but the estimate");
        assert_eq!(by_pace(20.0, 30.0, Duration::from_secs(60)), 60.0);
    }
}
