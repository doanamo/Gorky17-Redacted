//! The animated scenery's frames made finer by the model (upscale_model/). Every frame of a background sprite is asked for as it
//! lies on the map, so that it meets the map's finer picture without a seam. They are shown only together, once all are
//! there and the map's own is under them: one by one, an animation would jump between the two looks. Until then, and while they fade
//! in, the usual ones are drawn, whose shapes stay (renderer.rs, `plane_sprite`).
//!
//! Scenery that moves (the observatory's bridge) keeps the frames made where it first stood still.

use super::upscale_model::finer::{self, Finer, Texture};
use super::upscale_model::Kind;
use super::upscale_model::tiles::Source;
use bridge::location::BackgroundSprite;
use bridge::sprites::SpriteSet;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

/// A sprite's frames at one place.
struct Frames {
    map: u64,
    /// The set they are made as (`finer::next_set`).
    set: u32,
    at: [i32; 2],
    /// Draws at `at`; its frames are asked for from `STILL` on.
    still: u32,
    /// By number; None: an empty one.
    asked: Vec<Option<Finer>>,
    /// When all were there, and whether they were only read.
    whole: Option<(Instant, bool)>,
}

/// What a frame's file is named.
pub const FRAME: &str = "frame";
const STILL: u32 = 10;
/// At most this many sprites are followed; past it they all start again.
const MOST: usize = 512;

static ALL: LazyLock<Mutex<HashMap<(BackgroundSprite, SpriteSet), Frames>>> = LazyLock::new(Default::default);

/// The map the sprites lie on: its key, size and colours.
pub struct Map<'a> {
    pub key: u64,
    pub size: (usize, usize),
    pub colours: &'a Arc<Vec<u32>>,
}

/// The finer picture of `sprite`'s frame `number`, once it shows more than the usual one.
pub fn shown(sprite: (BackgroundSprite, SpriteSet), number: u32) -> Option<Texture> {
    let all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let f = all.get(&sprite)?;
    let (since, kept) = f.whole?;
    if finer::weight(since, kept) < 0.5 {
        return None;
    }
    Some(f.asked.get(number as usize)?.as_ref()?.now()?.0.clone())
}

/// The finer pictures of `sprite`'s frames `numbers` (now and before), drawn with their corner at `at`, and their weight.
/// `frame`: the size and the colours of a frame by its number (None: empty). `map_ready`: the map's own is shown there.
pub fn textures(sprite: (BackgroundSprite, SpriteSet), numbers: [u32; 2], at: [i32; 2], map: Map, map_ready: bool, frame: impl Fn(u32) -> Option<((usize, usize), Arc<Vec<u32>>)>) -> Option<([Texture; 2], f32)> {
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() >= MOST || all.values().any(|f| f.map != map.key) {
        all.clear();
    }
    let new = || Frames { map: map.key, set: finer::next_set(), at, still: 0, asked: Vec::new(), whole: None };
    let f = all.entry(sprite).or_insert_with(new);
    let count = sprite.1.frame_count().get() as usize;
    if f.asked.len() < count {
        if f.at != at {
            *f = new();
        }
        f.still += 1;
        // One a draw: each frame's colours take the CPU a moment.
        if f.still >= STILL {
            let number = f.asked.len() as u32;
            f.asked.push(frame(number).and_then(|(size, colours)| {
                let source = Source { picture: map.colours.clone(), size: map.size, part: Some((at, size, colours)) };
                finer::ask(Kind::AnimatedScenery, FRAME.into(), source, f.set)
            }));
        }
        return None;
    }
    if f.whole.is_none() && map_ready && f.asked.iter().flatten().all(|a| a.now().is_some()) {
        f.whole = Some((Instant::now(), f.asked.iter().flatten().all(Finer::was_kept)));
        super::upscale_model::log(|| format!("the animated scenery at {},{} fades in, {count} frames", at[0], at[1]));
    }
    let (since, kept) = f.whole?;
    let texture = |i: u32| Some(f.asked.get(i as usize)?.as_ref()?.now()?.0.clone());
    Some(([texture(numbers[0])?, texture(numbers[1])?], finer::weight(since, kept)))
}
