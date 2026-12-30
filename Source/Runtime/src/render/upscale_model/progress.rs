//! How much of the game is upscaled, for the main menu's label (version_label.rs): of the pictures in the list of all, those of the
//! kinds that are on, as the launcher's Upscaler tab counts them. The files are looked at once for each list
//! read (soon.rs), then each picture is counted as it is kept (queue.rs).

use super::{Kind, queue, settings};
use settings::upscaler::List;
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

/// Counts anew by `list`.
pub fn count(list: &List) {
    let Some(settings) = settings() else { return };
    // Held all the while: one kept meanwhile is either seen here or taken off after.
    let mut progress = progress();
    let mut now = Progress { missing: HashMap::new(), made: 0, all: 0 };
    for p in list.pictures.iter().filter(|p| super::on(p.kind)) {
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

/// How many are made, of how many, and whether more are being made now. None before they are counted, and once all are made.
pub fn left() -> Option<(usize, usize, bool)> {
    let (made, all) = progress().as_ref().map(|p| (p.made, p.all)).filter(|(made, all)| made < all)?;
    Some((made, all, queue::is_working()))
}
