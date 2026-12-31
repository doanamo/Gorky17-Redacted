//! How much of the game is upscaled, for the menu's label (version_label.rs): of the pictures in the list of all, those of the
//! kinds that are on, as the launcher's Upscaler tab counts them. The files are looked at once,
//! at the start (soon.rs), then each picture is counted as it is kept (queue.rs).

use super::{Kind, queue, settings};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

/// Those still missing, and how often the list has each.
struct Progress {
    missing: HashMap<(Kind, String), usize>,
    made: usize,
    all: usize,
}

static PROGRESS: Mutex<Option<Progress>> = Mutex::new(None);

fn progress() -> MutexGuard<'static, Option<Progress>> {
    PROGRESS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Counts them, once.
pub fn count() {
    let Some(settings) = settings() else { return };
    // Held all the while: one kept meanwhile is either seen here or taken off after.
    let mut progress = progress();
    let mut now = Progress { missing: HashMap::new(), made: 0, all: 0 };
    for p in super::listed() {
        now.all += 1;
        if settings.kept(p.kind, &p.stem).exists() {
            now.made += 1;
        } else {
            *now.missing.entry((p.kind, p.stem.clone())).or_default() += 1;
        }
    }
    *progress = Some(now);
}

/// A picture is kept.
pub fn made(kind: Kind, stem: &str) {
    if let Some(now) = &mut *progress() {
        now.made += now.missing.remove(&(kind, stem.into())).unwrap_or(0);
    }
}

/// Whether all of the list are made. False before they are counted.
pub fn is_complete() -> bool {
    progress().as_ref().is_some_and(|p| p.missing.is_empty())
}

/// Whether one of the list may be missing in `location`: its map, which has its name, or any animated scenery, whose names don't tell where it is.
pub fn may_miss(location: &str) -> bool {
    let is_there = |(kind, stem): &(Kind, String)| match kind {
        Kind::Backgrounds => stem.strip_prefix(location).is_some_and(|rest| rest.starts_with('-')),
        kind => *kind == Kind::AnimatedScenery,
    };
    progress().as_ref().is_none_or(|p| p.missing.keys().any(is_there))
}

/// How many are made, of how many, and whether more are being made now. None before they are counted, and once all are made.
pub fn left() -> Option<(usize, usize, bool)> {
    let (made, all) = progress().as_ref().map(|p| (p.made, p.all)).filter(|(made, all)| made < all)?;
    Some((made, all, queue::is_working()))
}
