//! A location's pictures made before it is shown: its loading screen stays until those it doesn't have yet are made, but
//! no longer than the setting `ai-upscaler-loading-wait`. Meanwhile there is no game to leave anything to, so the
//! model has the whole GPU and CPU (headroom.rs). What isn't done by then is made while the game is played.
//!
//! They are asked for even if the wait is 0: so they come before all that is left of earlier locations (queue.rs).
//!
//! These are the location's map, its animated scenery, the textures of its models, the heroes' portraits and the panel.

use super::{Kind, every_picture, finer, headroom, queue, settings};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// Counts pictures still to be made: one for each `Left` there is.
#[derive(Clone, Default)]
pub struct Counter(Arc<AtomicUsize>);

pub struct Left(Arc<AtomicUsize>);

impl Counter {
    pub fn one(&self) -> Left {
        self.0.fetch_add(1, Ordering::Relaxed);
        Left(self.0.clone())
    }

    pub fn left(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

impl Left {
    /// The picture is kept.
    pub fn done(self) {}
}

/// Also where it can't be made: nothing is left to wait for.
impl Drop for Left {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Part of the hook on `stop_loading_animation`: the location is loaded, its loading screen still up. `turn` lets it go on
/// for a moment.
pub fn wait(turn: impl Fn()) {
    let Some(settings) = settings().filter(|s| (s.while_playing || !s.loading_wait.is_zero()) && !every_picture::runs()) else { return };
    let started = Instant::now();
    let counter = Counter::default();
    headroom::set_free(true);
    let models = every_picture::textures(every_picture::loaded_textures()).into_iter().map(|(_, s)| (Kind::Textures, every_picture::TEXTURE.to_string(), s, 0));
    let small = every_picture::small_pictures(true).into_iter().map(|(kind, s)| (kind, every_picture::SMALL_PICTURE.to_string(), s, 0));
    for (kind, name, source, set) in crate::render::background_plane::model_sources().into_iter().chain(models).chain(small) {
        finer::ask_to_keep(kind, name, source, set, counter.one());
    }
    let (asked, asking) = (counter.left(), started.elapsed());
    while counter.left() > 0 && started.elapsed() < settings.loading_wait {
        turn();
    }
    let left = counter.left();
    headroom::set_free(false);
    queue::forget();
    super::log(|| format!("the loading screen stayed {:.2} s for {asked} pictures, {left} left; {:.0} ms of it to ask for them", started.elapsed().as_secs_f64(), asking.as_secs_f64() * 1e3));
}
