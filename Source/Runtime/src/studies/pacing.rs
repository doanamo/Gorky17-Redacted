//! pacing.rs: `--log-pacing`, one line per frame on where the time between two `Flip`s goes, to
//! find why a frame misses a display refresh (`PERFORMANCE.md`, "Frame pacing").
//!
//! A frame shows at the display's next refresh after its `Flip` (vsync.rs): the game thread
//! works, then waits for a refresh the display link counts on the main thread. A frame is late
//! when the game thread's work runs past a refresh, or when the main thread counts the refresh
//! late (it also handles the window's events). Per frame:
//! - `work`: the game thread from the end of the last wait to this `Flip`; `wait`: in `Flip` for
//!   the refresh; `refreshes`: how many the display link counted meanwhile (1 when on time).
//! - `late`: the most any of those refresh calls ran after its refresh (the display link's
//!   `timestamp`), on the main thread.
//! - `present`: the presenter thread's time drawing the window's picture (`display.rs`,
//!   `present`, waiting for a drawable included), and how many; `moves`: mouse moves the main
//!   thread handled, and their time.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static ON: AtomicBool = AtomicBool::new(false);

pub fn set_enabled(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// What the main thread did since the last frame's line.
#[derive(Default)]
struct Main {
    refreshes: u32,
    late: Duration,
    presents: u32,
    present: Duration,
    moves: u32,
    move_time: Duration,
}

static MAIN: Mutex<Main> = Mutex::new(Main { refreshes: 0, late: Duration::ZERO, presents: 0, present: Duration::ZERO, moves: 0, move_time: Duration::ZERO });
/// The end of the last `Flip`'s wait (game thread).
static LAST_WAKE: Mutex<Option<Instant>> = Mutex::new(None);

/// A refresh counted (vsync.rs, main thread), `late` after the display's refresh.
pub fn refresh(late: Duration) {
    if enabled() {
        let mut m = MAIN.lock().unwrap();
        m.refreshes += 1;
        m.late = m.late.max(late);
    }
}

/// The window's picture drawn (window.rs, main thread), in `took`.
pub fn present(took: Duration) {
    if enabled() {
        let mut m = MAIN.lock().unwrap();
        m.presents += 1;
        m.present += took;
    }
}

/// A mouse move handled (window.rs, main thread), in `took`.
pub fn mouse_move(took: Duration) {
    if enabled() {
        let mut m = MAIN.lock().unwrap();
        m.moves += 1;
        m.move_time += took;
    }
}

/// `Flip` (ddraw.rs, game thread): it began waiting at `waiting` and waited `waited`.
pub fn frame(frame: u32, waiting: Instant, waited: Duration) {
    if !enabled() {
        return;
    }
    let mut wake = LAST_WAKE.lock().unwrap();
    let work = wake.map_or(Duration::ZERO, |w| waiting.saturating_duration_since(w));
    *wake = Some(waiting + waited);
    let m = std::mem::take(&mut *MAIN.lock().unwrap());
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    eprintln!(
        "pacing: frame {frame} work {:.2} ms, wait {:.2} ms, refreshes {}, late {:.2} ms, present {:.2} ms in {}, moves {} in {:.2} ms",
        ms(work), ms(waited), m.refreshes, ms(m.late), ms(m.present), m.presents, m.moves, ms(m.move_time)
    );
}
