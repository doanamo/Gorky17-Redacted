//! A location's pictures made before it is shown: its loading screen stays until those it doesn't have yet are made, but
//! no longer than the setting `ai-upscaler-loading-wait`. Meanwhile there is no game to leave anything to, so the
//! model has the whole GPU and CPU (headroom.rs). What isn't done by then is made while the game is played.
//!
//! It waits only for what shows at once: the map and its animations in view, the textures of its models, the heroes' portraits, the panel and
//! the icons of what the party has. The rest of the map is asked for with them, but not waited for (queue.rs). Even
//! if the wait is 0 they are asked for here: so they come before all that is left of earlier locations.

use super::queue::{self, Need};
use super::{Kind, every_picture, finer, headroom, settings};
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
    headroom::set_free(true);
    // Until its first frame tells it better.
    queue::look(crate::render::background_plane::view());
    let small = |(kind, source)| (kind, every_picture::SMALL_PICTURE.to_string(), source, 0);
    let models = every_picture::textures(every_picture::loaded_textures()).into_iter().map(|(_, s)| (Kind::Textures, every_picture::TEXTURE.to_string(), s, 0));
    let soon = every_picture::small_pictures(true).into_iter().chain(items()).map(small);
    for (kind, name, source, set) in crate::render::background_plane::model_sources().into_iter().chain(models).chain(soon) {
        finer::ask_to_keep(kind, name, source, set, None, None);
    }
    let asking = started.elapsed();
    let missing = || queue::missing(Need::Models);
    while missing() > 0 && started.elapsed() < settings.loading_wait {
        turn();
    }
    let (left, unseen) = (missing(), queue::missing(Need::Left));
    headroom::set_free(false);
    queue::forget();
    super::log(|| format!("the loading screen stayed {:.2} s, {left} pictures left that show now, {unseen} in all; {:.0} ms of it to ask for them", started.elapsed().as_secs_f64(), asking.as_secs_f64() * 1e3));
}

/// The icons of what the party has.
fn items() -> Vec<(Kind, super::tiles::Source)> {
    if !super::on(Kind::ItemIcons) {
        return Vec::new();
    }
    let items = bridge::world::objects(4096).filter_map(|o| o.as_item()).filter(|i| i.owner().get_checked().is_some_and(|name| !name.to_bytes().is_empty()));
    let sets: std::collections::HashSet<_> = items.filter_map(|i| i.sprite().get()).collect();
    let look = |set: bridge::sprites::SpriteSet| crate::render::item_icons::look(set, 1, &crate::platform::mac::cursor::guest_frame(set, 1)?);
    let sources = sets.into_iter().filter_map(look).flat_map(|l| l.model_sources());
    sources.map(|(size, colours)| (Kind::ItemIcons, super::tiles::Source { picture: Arc::new(colours), size, part: None })).collect()
}
