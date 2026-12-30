//! From the game's launch on: first the main menu's background, which is waited for before the menu is shown, but no
//! longer than a loading screen would (`ai-upscaler-loading-wait`); then every picture of the game not made yet, behind all
//! that a location asks for (queue.rs), while the start-up videos play, in the menu and while playing.
//!
//! **What there is to make** is told by the list of every_picture.rs, and the pictures of locations not loaded yet are read from
//! where its run keeps them (originals.rs). Where these aren't there, or were made from something else, the game starts such
//! a run beside itself: without a window, once, some seconds long. It ends with the game.
//!
//! **The menu's background** (`gfx_3d\menu.msh`) is four textures, which the game multiplies onto grey. The renderer
//! takes only solid textures for a model's, so these are known by their texels (`menu_texture`).

use super::ahead::Counter;
use super::finer::Finer;
use super::{Kind, cache, every_picture, finer, headroom, originals, settings};
use settings::upscaler::{List, made_from};
use std::collections::HashSet;
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// At most this many pictures are queued at a time: they lie in memory.
const QUEUED: usize = 24;

/// The menu's textures asked for, by their texels' key. Empty where there is no model for them.
static MENU_TEXTURES: OnceLock<Vec<(u64, Finer)>> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);

/// The game is about to start.
pub fn start() {
    if settings().is_none() || every_picture::runs() || crate::state().clock.is_deterministic() {
        return;
    }
    STARTED.store(true, Ordering::Relaxed);
    headroom::set_launching(true);
    super::queue::spawn("finer pictures ahead", || {
        let there = super::on(Kind::Textures) && super::model_is_there();
        let textures = if there { every_picture::textures(every_picture::MENU.map(String::from).into()) } else { Vec::new() };
        let ask = |(_, source): (String, super::tiles::Source)| {
            let key = cache::key(source.part.as_ref().map_or(&source.picture, |p| &p.2));
            Some((key, finer::ask(Kind::Textures, every_picture::TEXTURE.into(), source, 0)?))
        };
        let _ = MENU_TEXTURES.set(textures.into_iter().filter_map(ask).collect());
        if super::model_is_there() {
            queue_all();
        }
    });
}

/// The main menu is about to be shown, or a location to be loaded without it: the launch is over.
pub fn over() {
    headroom::set_launching(false);
}

/// The main menu's tick: at the first one waits for its background. `turn` lets the game's other threads go on for a moment.
pub fn menu(turn: impl Fn()) {
    if !STARTED.swap(false, Ordering::Relaxed) {
        return;
    }
    let (Some(settings), started) = (settings(), Instant::now()) else { return };
    let left = || !menu_is_there();
    while left() && started.elapsed() < settings.loading_wait {
        turn();
    }
    super::log(|| format!("the main menu waited {:.2} s for its background{}", started.elapsed().as_secs_f64(), if left() { ", which isn't there yet" } else { "" }));
    over();
}

/// Whether the menu's background is made, or none is to be.
fn menu_is_there() -> bool {
    MENU_TEXTURES.get().is_some_and(|t| t.iter().all(|(_, finer)| finer.now().is_some()))
}

/// The model's picture of the menu's texture with these texels.
pub fn menu_texture(texels: &[u32]) -> Option<Finer> {
    let textures = MENU_TEXTURES.get().filter(|t| !t.is_empty())?;
    let key = cache::key(texels);
    textures.iter().find(|(k, _)| *k == key).map(|(_, finer)| finer.clone())
}

/// Queues every picture not made yet, a few at a time.
fn queue_all() {
    let Some(settings) = settings() else { return };
    let counter = Counter::default();
    let ask = |kind: Kind, name: String, source, set| {
        while counter.left() >= QUEUED {
            std::thread::sleep(Duration::from_millis(100));
        }
        finer::ask_ahead(kind, name, source, set, counter.one());
    };
    let cache = crate::upscaler_cache();
    let of = made_from(&crate::game_files(), |setting| crate::on(&format!("--{setting}")));
    let read = || List::read(&cache).filter(|l| l.of == of);
    // Those of the location's pictures that aren't made, by their names.
    let missing = |list: &List, location: &str| -> HashSet<String> {
        list.pictures.iter().filter(|p| p.location == location && super::on(p.kind) && !settings.kept(p.kind, &p.stem).exists()).map(|p| p.stem.clone()).collect()
    };
    let locations = |list: &List| {
        let mut names: Vec<String> = list.pictures.iter().map(|p| p.location.clone()).filter(|l| !l.is_empty()).collect();
        names.dedup();
        names.retain(|l| !missing(list, l).is_empty());
        names
    };
    let mut list = read();
    let whole = list.as_ref().is_some_and(|list| locations(list).iter().all(|l| originals::are_there(&cache, l)));
    // The run measures the GPU's speed: not while the menu's background is waited for.
    let started = Instant::now();
    while !menu_is_there() && started.elapsed() < settings.loading_wait {
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut run = if whole { None } else { list_beside() };
    if list.as_ref().is_none_or(|list| !missing(list, "").is_empty()) {
        for (_, source) in every_picture::textures(every_picture::all_model_textures()) {
            ask(Kind::Textures, every_picture::TEXTURE.into(), source, 0);
        }
        for (kind, source) in every_picture::small_pictures(false) {
            ask(kind, every_picture::SMALL_PICTURE.into(), source, 0);
        }
    }
    if let Some(run) = &mut run {
        // `wait` would close its input first, and so end it.
        let input = run.stdin.take();
        let ended = run.wait();
        drop(input);
        super::log(|| format!("the run that lists the game's pictures ended: {ended:?}"));
        list = read();
    }
    let Some(list) = list else { return };
    let started = Instant::now();
    let locations = locations(&list);
    super::log(|| format!("{} locations have pictures to make", locations.len()));
    for location in locations {
        let missing = missing(&list, &location);
        for (kind, name, source, set) in originals::read(&cache, &location).unwrap_or_default() {
            if missing.contains(&every_picture::stem(&name, &source)) {
                ask(kind, name, source, set);
            }
        }
    }
    while counter.left() > 0 {
        std::thread::sleep(Duration::from_secs(1));
    }
    super::log(|| format!("every picture of the game is made, after {:.0} s", started.elapsed().as_secs_f64()));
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
