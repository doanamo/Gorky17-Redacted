//! What is made before it is needed: no more than what the player soon gets to, so that the computer rests once that is there.
//! What is shown now, or by the location's loading screen, is asked for by those who draw it and by ahead.rs.
//!
//! **The plan** (`plan`) follows the game's own scripts (routes.rs) from the location the party is in, in the order of
//! `queue::Need`: what is seen on arriving behind the doors nearby; the location's battles still to come, the nearest first, with
//! their fighters; then the locations further on, up to the next part of the story: from the port the museum, from there the city, from there
//! the laboratory. In a battle it is that of the location around it, whose background comes in too. In the main menu
//! it is only the location last played (`LAST`), or the first.
//!
//! **With a frame rate of its own** (`neural-upscaler-frame-rate`) all the rest of the game follows, the later locations first: the game keeps
//! to that rate (`frame_rate`; vsync.rs, clock.rs) until everything is made, then goes back to its own once and stays there. Resting
//! between two locations would change the rate again and again.
//!
//! It is made anew when the party has walked some way, a battle was fought or the location changed. The portraits, the interface and the
//! items' icons are few and needed anywhere: they are asked for once, at the start.
//!
//! The pictures of locations not loaded come from where the run that lists all keeps them (originals.rs). Where they aren't there, or were
//! made from something else, the game starts such a run beside itself: without a window, once, some seconds long. It ends with the game.

use super::ahead::Counter;
use super::queue::{self, Ahead, Need};
use super::routes::{Routes, is_battle};
use super::{Kind, every_picture, finer, history, originals, progress, settings};
use settings::upscaler::{List, made_from};
use std::collections::HashSet;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// At most this many pictures are queued ahead at a time: they lie in memory.
const QUEUED: usize = 24;
/// The plan is made anew after about this many of the map's pixels.
const WALKED: i32 = 384;
/// The game's state is read this often.
const EVERY: Duration = Duration::from_secs(1);
/// The file in the cache that names the location played last.
const LAST: &str = "Location.txt";
/// Where a new game begins.
const FIRST: &str = "01_port";
/// What of a location is seen on arriving at a point: a frame of the widest picture around it.
const SEEN: [i32; 2] = [430, 240];

/// What the plan depends on.
#[derive(Clone, PartialEq, Default, Debug)]
struct Situation {
    /// The location loaded: a battle too. None in the main menu before one was.
    here: Option<String>,
    /// The party's place on the map, in steps of `WALKED`: in a battle that on the map around it, as the next one.
    party: Option<[i32; 2]>,
    /// The variables of the level's script that are 0.
    off: HashSet<String>,
}

/// Every picture of the game is made: once so, for the rest of the run.
static ALL_MADE: AtomicBool = AtomicBool::new(false);

/// The most frames a second now, for the upscaler's sake.
pub fn frame_rate() -> Option<u32> {
    let settings = settings()?;
    settings.frame_rate.filter(|_| settings.while_playing && !ALL_MADE.load(Ordering::Relaxed) && !every_picture::runs())
}

static SITUATION: LazyLock<Mutex<Situation>> = LazyLock::new(Mutex::default);
static CHANGED: Condvar = Condvar::new();

fn situation() -> MutexGuard<'static, Situation> {
    SITUATION.lock().unwrap_or_else(|e| e.into_inner())
}

/// A location is about to be loaded: the sprite pack `path` (`…\dat\<folder>\sprite.dat`) names it.
pub fn location(path: &str) {
    if settings().is_none() || every_picture::runs() {
        return;
    }
    if let Some(name) = path.rsplit(['\\', '/']).nth(1).map(str::to_lowercase) {
        let mut now = situation();
        // In a battle what counts is where the party left the location around it, and which battles it had fought there.
        let kept = if is_battle(&name) { std::mem::take(&mut *now) } else { Situation::default() };
        *now = Situation { here: Some(name), ..kept };
        drop(now);
        CHANGED.notify_all();
    }
}

/// Each frame of a location, on the game's thread: `view`: the part of the map drawn.
pub fn look(view: [i32; 4]) {
    static LAST_READ: Mutex<Option<Instant>> = Mutex::new(None);
    if settings().is_none() || every_picture::runs() {
        return;
    }
    queue::look(view);
    let mut last = LAST_READ.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|l| l.elapsed() < EVERY) {
        return;
    }
    *last = Some(Instant::now());
    if situation().here.as_deref().is_none_or(is_battle) {
        return;
    }
    let party = bridge::heroes::ACTIVE_HERO.get().and_then(|h| h.character().map_point()).map(|(x, y)| [x.div_euclid(WALKED), y.div_euclid(WALKED)]);
    let level = bridge::program::CURRENT_LEVEL.get().and_then(|l| l.object().script().get());
    let entries = level.into_iter().flat_map(|s| s.entries(1000)).filter(|e| e.value_type().get() == bridge::script::SCRIPT_INT && e.value().get() == 0);
    let off = entries.filter_map(|e| e.name_text()).collect();
    let mut now = situation();
    if now.party != party || now.off != off {
        (now.party, now.off) = (party, off);
        CHANGED.notify_all();
    }
}

/// What of a location is to be made.
#[derive(Clone, PartialEq, Debug)]
enum What {
    /// Its background and animations, or what of them lies in this part of the map; the rest of the background when there is nothing else.
    Scenery(Option<[i32; 4]>),
    Background,
    Animations,
    /// Its characters' and objects' textures.
    Models,
    /// Those of all models of the game.
    AllModels,
}

#[derive(Clone, PartialEq, Debug)]
struct Goal {
    need: Need,
    order: u32,
    location: String,
    what: What,
}

impl Goal {
    fn planned(&self) -> history::Planned {
        let (kinds, near): (&[Kind], _) = match self.what {
            What::Scenery(near) => (&[Kind::Backgrounds, Kind::AnimatedScenery], near),
            What::Background => (&[Kind::Backgrounds], None),
            What::Animations => (&[Kind::AnimatedScenery], None),
            What::Models | What::AllModels => (&[Kind::Textures], None),
        };
        history::Planned { kinds, need: self.need, order: self.order, near }
    }
}

/// The location loaded, or the main menu.
pub fn here() -> String {
    situation().here.clone().unwrap_or_else(|| "menu".into())
}

/// All of the game: the location's own first, then the later ones, then those before it.
fn rest(locations: &[String], centre: &str) -> Vec<Goal> {
    let at = locations.iter().position(|l| l == centre).unwrap_or(0);
    let scenery = locations[at..].iter().chain(&locations[..at]).map(|l| (l.clone(), What::Scenery(None)));
    let models = [(String::new(), What::AllModels)];
    models.into_iter().chain(scenery).enumerate().map(|(i, (location, what))| Goal { need: Need::Rest, order: i as u32, location, what }).collect()
}

/// What comes soon, the most important first.
fn plan(routes: &Routes, now: &Situation, centre: &str) -> Vec<Goal> {
    let goal = |need, order, location: &str, what| Goal { need, order, location: location.into(), what };
    // Its own were asked for as it was loaded, else it is around the battle, or the menu's.
    let around = [goal(Need::Map, 0, centre, What::Background), goal(Need::Animations, 0, centre, What::Animations)];
    let around = around.into_iter().filter(|_| now.here.as_deref() != Some(centre));
    if now.here.is_none() {
        return around.collect();
    }
    let party = now.party.map(|p| p.map(|v| v * WALKED + WALKED / 2));
    let mut all: Vec<Goal> = around.collect();
    for (order, to, arrival) in routes.nearby(centre, party) {
        let seen = arrival.map(|[x, y]| [x - SEEN[0], y - SEEN[1], x + SEEN[0], y + SEEN[1]]);
        all.push(goal(Need::Nearby, order, &to, What::Scenery(seen)));
    }
    for (order, to) in routes.battles(centre, party, &now.off).into_iter().filter(|(_, to)| now.here.as_ref() != Some(to)) {
        all.push(goal(Need::Battles, order, &to, What::Scenery(None)));
        all.push(goal(Need::Battles, order, &to, What::Models));
    }
    for (order, to) in routes.further(centre).into_iter().enumerate() {
        all.push(goal(Need::Next, order as u32 + 1, &to, What::Scenery(None)));
    }
    all.sort_by_key(|g| (g.need, g.order));
    all
}

/// What would be made ahead in the main menu and in each location as one comes to it (`--neural-upscaler-cache plan`).
pub fn print_plans() {
    let routes = Routes::read(every_picture::locations());
    let tell = |here: Option<String>, centre: &str| {
        let goals = plan(&routes, &Situation { here: here.clone(), ..Situation::default() }, centre);
        println!("{}{}", here.as_deref().unwrap_or("the menu"), if here.as_deref() == Some(centre) { String::new() } else { format!(" (around it {centre})") });
        for g in goals {
            println!("    {:?} {}: {} {}", g.need, g.order, g.location, named(&g.what));
        }
    };
    tell(None, FIRST);
    for here in every_picture::locations().iter().map(|l| l.to_lowercase()) {
        let centre = routes.back(&here).unwrap_or(&here).to_string();
        tell(Some(here), &centre);
    }
}

/// Makes what comes soon for as long as the game runs, on a thread of its own.
pub fn work() {
    let Some(settings) = settings() else { return };
    let small = Counter::default();
    for (kind, source, _) in every_picture::small_pictures(false).into_iter().filter(|p| !super::is_remade(p.2)) {
        finer::ask_to_keep(kind, every_picture::SMALL_PICTURE.into(), source, 0, Some(small.one()), Some(Ahead { need: Need::Left, order: 0, near: None }));
    }
    let started = Instant::now();
    let cache = crate::upscaler_cache();
    let routes = Routes::read(every_picture::locations());
    super::log(|| format!("the ways between the locations read in {:.0} ms", started.elapsed().as_secs_f64() * 1e3));
    let of = made_from(&crate::game_files(), |setting| crate::on(&format!("--{setting}")));
    let read = || List::read(&cache).filter(|l| l.of == of);
    let mut list = read();
    let tell = |list: &Option<List>| list.iter().for_each(|l| {
        history::list(l.pictures.iter().map(|p| (p.stem.clone(), p.location.to_lowercase())));
        progress::count(l);
    });
    tell(&list);
    let has_all = |list: &List| list.pictures.iter().map(|p| &p.location).filter(|l| !l.is_empty()).collect::<HashSet<_>>().into_iter().all(|l| originals::are_there(&cache, l));
    let mut run = if list.as_ref().is_some_and(has_all) { None } else { list_beside() };
    let nothing_missing = |list: &List| list.pictures.iter().all(|p| !super::is_wanted(p) || settings.kept(p.kind, &p.stem).exists());
    if run.is_none() && list.as_ref().is_some_and(nothing_missing) {
        ALL_MADE.store(true, Ordering::Relaxed);
    }
    let locations: Vec<String> = every_picture::locations().iter().map(|l| l.to_lowercase()).collect();
    let mut centre = std::fs::read_to_string(cache.join(LAST)).map_or(FIRST.into(), |name| name.trim().to_string());
    let mut last: Option<Situation> = None;
    let mut waited = false;
    loop {
        if let Some(beside) = &mut run
            && let Ok(Some(ended)) = beside.try_wait()
        {
            super::log(|| format!("the run that lists the game's pictures ended: {ended}"));
            (run, list, last) = (None, read(), None);
            tell(&list);
        }
        let now = situation().clone();
        if last.as_ref() == Some(&now) {
            let now = situation();
            // Woken by a change, else to see whether the run beside ended.
            let quiet = if run.is_some() { EVERY } else { Duration::from_secs(60) };
            drop(CHANGED.wait_timeout_while(now, quiet, |s| Some(&*s) == last.as_ref()));
            waited = true;
            continue;
        }
        // While the party walks or a location comes up, not each step.
        if waited {
            std::thread::sleep(Duration::from_millis(300));
            waited = false;
        }
        let now = situation().clone();
        if let Some(here) = &now.here {
            let around = if is_battle(here) { routes.back(here).filter(|_| is_battle(&centre) || last.is_none()).map(String::from) } else { Some(here.clone()) };
            if let Some(around) = around.filter(|a| *a != centre) {
                let _ = std::fs::write(cache.join(LAST), &around);
                centre = around;
            }
        }
        last = Some(now.clone());
        queue::plan_anew();
        let mut goals = plan(&routes, &now, &centre);
        if frame_rate().is_some() {
            goals.extend(rest(&locations, &centre));
        }
        super::log(|| format!("the plan at {} {:?}: {}", now.here.as_deref().unwrap_or("the menu"), now.party, goals.iter().map(|g| format!("{:?} {} {} {}", g.need, g.order, g.location, named(&g.what))).collect::<Vec<_>>().join(", ")));
        history::plan(now.here.as_deref().unwrap_or(""), goals.iter().map(|g| (g.location.clone(), g.planned())));
        let Some(list) = &list else { continue };
        let (counter, started) = (Counter::default(), Instant::now());
        // Until the plan is another.
        let changed = || *situation() != now;
        let done = goals.iter().all(|goal| {
            feed(goal, list, settings, &routes, &counter, &changed);
            !changed()
        });
        // All of the game is made only with the small ones too, and by the list of a run that has ended.
        let whole = frame_rate().is_some() && run.is_none();
        while done && (counter.left() > 0 || whole && small.left() > 0) && !changed() {
            std::thread::sleep(Duration::from_millis(500));
        }
        if done && !changed() {
            super::log(|| format!("all that comes soon is made, after {:.0} s", started.elapsed().as_secs_f64()));
            if whole {
                eprintln!("gorky17: every asset of the game is upscaled: the frame rate is the game's own again");
                ALL_MADE.store(true, Ordering::Relaxed);
            }
        }
    }
}

fn named(what: &What) -> &'static str {
    match what {
        What::Scenery(Some(_)) => "on arriving",
        What::Scenery(None) => "scenery",
        What::Background => "background",
        What::Animations => "animations",
        What::Models => "models",
        What::AllModels => "all models",
    }
}

/// Queues what is missing of a goal, a few at a time.
fn feed(goal: &Goal, list: &List, settings: &super::Settings, routes: &Routes, counter: &Counter, changed: &dyn Fn() -> bool) {
    let ask = |kind: Kind, name: String, source, set, near| {
        while counter.left() >= QUEUED {
            if changed() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        finer::ask_to_keep(kind, name, source, set, Some(counter.one()), Some(Ahead { need: goal.need, order: goal.order, near }));
    };
    if goal.what == What::Models {
        for (_, source) in every_picture::textures_of_models(&routes.models(&goal.location)) {
            ask(Kind::Textures, every_picture::TEXTURE.into(), source, 0, None);
        }
        return;
    }
    if goal.what == What::AllModels {
        let missing: HashSet<&str> = list.pictures.iter().filter(|p| p.kind == Kind::Textures && !settings.kept(p.kind, &p.stem).exists()).map(|p| p.stem.as_str()).collect();
        if !missing.is_empty() {
            let all = every_picture::textures(every_picture::all_textures());
            for (_, source) in all.into_iter().filter(|(_, source)| missing.contains(every_picture::stem(every_picture::TEXTURE, source).as_str())) {
                ask(Kind::Textures, every_picture::TEXTURE.into(), source, 0, None);
            }
        }
        return;
    }
    let pictures = list.pictures.iter().filter(|p| p.location == goal.location && super::on(p.kind));
    let missing: HashSet<&str> = pictures.filter(|p| !settings.kept(p.kind, &p.stem).exists()).map(|p| p.stem.as_str()).collect();
    if missing.is_empty() {
        return;
    }
    let near = if let What::Scenery(near) = goal.what { near } else { None };
    for (kind, name, source, set) in originals::read(&crate::upscaler_cache(), &goal.location).unwrap_or_default() {
        let wanted = match (&goal.what, kind) {
            (What::Background, _) => kind == Kind::Backgrounds,
            (What::Animations, _) => kind == Kind::AnimatedScenery,
            // The others come with the locations further on.
            (_, Kind::AnimatedScenery) => near.zip(source.part.as_ref()).is_none_or(|(near, (at, size, _))| queue::meet(near, [at[0], at[1], at[0] + size.0 as i32, at[1] + size.1 as i32])),
            _ => true,
        };
        if changed() {
            return;
        }
        if wanted && missing.contains(every_picture::stem(&name, &source).as_str()) {
            ask(kind, name, source, set, near);
        }
    }
}

/// Starts a run of the game that lists the pictures and keeps their originals.
fn list_beside() -> Option<Child> {
    let logs = crate::upscaler_cache().parent()?.join("Logs");
    let log = std::fs::create_dir_all(&logs).and_then(|_| std::fs::File::create(logs.join("Upscaler.txt")));
    let mut command = Command::new(std::env::current_exe().ok()?);
    command.args(crate::upscaler_run("list"));
    // Its input ends with this program, and it with that.
    command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(log.map_or_else(|_| Stdio::null(), Stdio::from));
    let child = command.spawn().map_err(|e| super::warn(format!("no run to list the pictures: {e}"))).ok();
    super::log(|| "a run beside the game lists its pictures".into());
    child
}
