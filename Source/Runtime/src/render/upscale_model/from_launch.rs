//! From the game's launch on: first the main menu's background, logo and letters, which are waited for before the menu is shown, but no
//! longer than a loading screen would (`neural-upscaler-loading-wait`); then what comes soon (soon.rs), while the start-up videos
//! play, in the menu and while playing.
//!
//! **The menu's background** (`gfx_3d\menu.msh`) is four textures, which the game multiplies onto grey; its logo and letters are
//! blended as well. The renderer takes only solid textures for a model's, so these are known by their texels (`menu_texture`).

use super::finer::Finer;
use super::{Kind, cache, every_picture, finer, headroom, settings, soon};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// The menu's textures asked for, by their texels' key. Empty where there is no model for them.
static MENU_TEXTURES: OnceLock<Vec<(u64, Finer)>> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);

/// The game is about to start.
pub fn start() {
    if every_picture::tells_plans() {
        soon::print_plans();
        std::process::exit(0);
    }
    if settings().is_none() || every_picture::runs() || crate::state().clock.is_deterministic() {
        return;
    }
    STARTED.store(true, Ordering::Relaxed);
    headroom::set_launching(true);
    super::queue::spawn("finer pictures ahead", || {
        let there = super::on(Kind::Textures) && super::model_is_there();
        let textures = if there { every_picture::menu_textures() } else { Vec::new() };
        let ask = |(_, source): (String, super::tiles::Source)| {
            let key = cache::key(source.part.as_ref().map_or(&source.picture, |p| &p.2));
            Some((key, finer::ask_first(Kind::Textures, every_picture::TEXTURE.into(), source)?))
        };
        let _ = MENU_TEXTURES.set(textures.into_iter().filter_map(ask).collect());
        if super::model_is_there() {
            // The run beside the game would measure the GPU's speed while the menu's background is waited for.
            let started = Instant::now();
            while !menu_is_there() && settings().is_some_and(|s| started.elapsed() < s.loading_wait) {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            soon::work();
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
