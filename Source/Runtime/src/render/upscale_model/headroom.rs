//! What the game leaves free of the GPU at its frame rate, for work in the background (queue.rs).
//!
//! **The frame's time** is the one the frames are paced at now: 120, 60 or 30 a second by the display and the Mac's power
//! (vsync.rs).
//!
//! **The GPU** gets a turn a frame. How much is free can't be read off: Metal's times count a command buffer's waits as
//! work, and the GPU lowers its clock until little work fills the frame too. So it is tried out: the turn (`room`) grows
//! slowly while the GPU finishes the frame, the game's part and the window's, in the first half of its time (`EARLY`), stays as it
//! is while that takes longer, and shrinks at once where it comes close to the next refresh (`CLOSE`) or misses it. The frame rate
//! alone would tell too late: the game goes on at its rate while the window falls frames behind. A turn begins when the
//! frame is finished and ends before the next refresh, so a frame finished in the second half is no reason to give less: with
//! little to do the GPU slows down until its frames take that long. While the game holds its rate the turn is never less
//! than `HELD`, or the background would stand still for minutes at 120 frames a second.
//!
//! **A video** is the game's only work while it plays: a few pictures a second, decoded and drawn long before the next. So
//! there the GPU is taken for all but a rest between the turns.
//!
//! Without frames (a load) it goes on as at the last ones. With the window in the background other programs want
//! the GPU: at most a quarter of the time.

use objc2_metal::MTLSharedEvent;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The part of a frame's time within which the GPU's turn may grow if it has finished the frame, and after which it shrinks.
const EARLY: f64 = 0.5;
const CLOSE: f64 = 0.75;
/// The part after which nothing is begun.
const END: f64 = 0.85;
/// The part of a frame the GPU's turn grows by at each one in time, and its least, to notice when there is room again.
const GROWTH: f64 = 0.002;
const LEAST: f64 = 0.02;
/// Its least while the game holds its rate: fewer than `MISSED` of its frames of late missed their refresh.
const HELD: f64 = 0.1;
const MISSED: f64 = 0.02;
/// "Of late", in seconds.
const LATELY: f64 = 2.0;
/// The longest a turn may be: beyond it other programs would wait for the GPU.
const LONGEST: Duration = Duration::from_millis(34);
/// A longer time between two frames is a load, not a late frame.
const LOAD: Duration = Duration::from_millis(250);

/// The milliseconds in one of the GPU's command buffers at most: it can show the game's window between two, and other programs' where
/// it is free.
const SLICE: f64 = 3.0;
const FREE_SLICE: f64 = 8.0;

/// A turn while a video plays, and the rest after it.
const VIDEO_TURN: Duration = Duration::from_millis(30);
const VIDEO_REST: Duration = Duration::from_millis(2);

/// No game to leave anything to: a loading screen, or a run that only makes pictures.
static FREE: AtomicBool = AtomicBool::new(false);
/// The same from the launch until the main menu or a location.
static LAUNCHING: AtomicBool = AtomicBool::new(false);
static VIDEO: AtomicBool = AtomicBool::new(false);
/// Whether anything works in the background: only then are the frames measured.
static ON: AtomicBool = AtomicBool::new(false);
/// The game's last frame (renderer.rs, `copy_for_window`), which the GPU signals `ready` for.
static FRAME: AtomicU64 = AtomicU64::new(0);
static STATE: Mutex<State> = Mutex::new(State::new());
static CHANGED: Condvar = Condvar::new();

/// The last frame whose window picture is committed, and when.
static WINDOW: Mutex<(u64, Option<Instant>)> = Mutex::new((0, None));

struct State {
    frames: u64,
    /// When the last frame's refresh was, and the time between two.
    at: Option<Instant>,
    period: Duration,
    /// The longest the game's thread worked for a frame of late, in seconds.
    work: f64,
    /// The GPU's turn, as a part of the frame.
    room: f64,
    /// The parts of the frames of late that the GPU finished after `EARLY` and after `CLOSE`, and that missed their refresh.
    slow: f64,
    close: f64,
    missed: f64,
    seen: Seen,
}

/// For the log, since its last line.
#[derive(Default, Clone, Copy)]
pub struct Seen {
    pub frames: u32,
    /// Frames that missed a refresh, and those the GPU finished after `CLOSE`.
    pub late: u32,
    pub gpu_late: u32,
    /// Milliseconds: the period, the game's thread for a frame, the longest until the GPU had finished one, its turn.
    pub period: f64,
    pub work: f64,
    pub finished: f64,
    pub room: f64,
}

impl State {
    const fn new() -> State {
        let seen = Seen { frames: 0, late: 0, gpu_late: 0, period: 0.0, work: 0.0, finished: 0.0, room: 0.0 };
        State { frames: 0, at: None, period: Duration::from_nanos(16_666_667), work: 0.0, room: 0.1, slow: 0.0, close: 0.0, missed: 0.0, seen }
    }

    /// The milliseconds of the GPU's turn.
    fn turn(&self) -> f64 {
        let most = if crate::platform::mac::window::in_background() { 0.25 } else { END };
        self.period.min(LONGEST).as_secs_f64() * 1e3 * self.room.min(most)
    }

    /// The GPU's turn shrunk to `part`.
    fn shrink(&mut self, part: f64) {
        self.room = (self.room * part).max(self.least());
    }

    fn least(&self) -> f64 {
        if self.missed < MISSED { HELD } else { LEAST }
    }

    /// The GPU has finished a frame after the part `took` of its time.
    fn finished(&mut self, took: f64) {
        let frame = self.period.as_secs_f64();
        self.slow = lately(self.slow, took > EARLY, frame);
        self.close = lately(self.close, took > CLOSE, frame);
        if took > CLOSE {
            self.seen.gpu_late += 1;
            self.shrink(0.7);
        } else if took <= EARLY {
            self.room = (self.room + GROWTH).min(END);
        }
        self.room = self.room.max(self.least());
    }
}

/// The longest of late: `new`, or `old` forgotten by a fiftieth a frame.
fn longest(old: f64, new: f64) -> f64 {
    new.max(old + (new - old) * 0.02)
}

/// The part of the time of late that something was so, after another `seconds` in which it was or wasn't.
fn lately(part: f64, now: bool, seconds: f64) -> f64 {
    part + (now as u8 as f64 - part) * (seconds / LATELY).min(1.0)
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// All of the GPU is free from now on, or no longer.
pub fn set_free(free: bool) {
    FREE.store(free, Ordering::Relaxed);
    CHANGED.notify_all();
}

pub fn is_free() -> bool {
    FREE.load(Ordering::Relaxed) || LAUNCHING.load(Ordering::Relaxed) && !VIDEO.load(Ordering::Relaxed)
}

/// The game is starting, and draws nothing yet, or no longer.
pub fn set_launching(launching: bool) {
    LAUNCHING.store(launching, Ordering::Relaxed);
    CHANGED.notify_all();
}

/// A video starts or ends.
pub fn set_video(plays: bool) {
    VIDEO.store(plays, Ordering::Relaxed);
    CHANGED.notify_all();
}

/// Whether a video plays, in a window that isn't in the background.
pub fn in_video() -> bool {
    VIDEO.load(Ordering::Relaxed) && !crate::platform::mac::window::in_background()
}

/// The longest one of the GPU's command buffers may be now, in milliseconds.
pub fn slice() -> f64 {
    if is_free() { FREE_SLICE } else { SLICE }
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The game's commands for frame `number` are committed.
pub fn committed(number: u64) {
    FRAME.store(number, Ordering::Release);
}

/// The window's picture of frame `number` is about to be committed (display.rs): before that it may wait for the screen,
/// which is not the GPU's doing.
pub fn window_committed(number: u64) {
    if on() {
        *WINDOW.lock().unwrap_or_else(|e| e.into_inner()) = (number, Some(Instant::now()));
    }
}

/// `Flip` (ddraw.rs), once the frame is on its way: it had waited `waited` from `waiting` for the refresh, and refreshes come
/// every `period`.
pub fn frame(waiting: Instant, waited: Duration, period: Duration) {
    if !on() {
        return;
    }
    let mut s = state();
    let at = waiting + waited;
    let last = s.at.replace(at);
    s.frames += 1;
    s.period = if period.is_zero() { s.period } else { period };
    if let Some(since) = last.map(|l| at.saturating_duration_since(l)).filter(|d| *d < LOAD) {
        s.work = longest(s.work, since.saturating_sub(waited).min(s.period).as_secs_f64());
        if crate::platform::mac::window::in_background() {
            // Paced more slowly than the refreshes: nothing to learn.
        } else if since > s.period.mul_f64(1.5) {
            s.missed = lately(s.missed, true, since.as_secs_f64());
            s.seen.late += 1;
            s.shrink(0.5);
        } else {
            s.missed = lately(s.missed, false, since.as_secs_f64());
        }
    }
    s.seen.frames += 1;
    drop(s);
    CHANGED.notify_all();
}

/// Waits for the GPU's next turn, after frame `seen` (0 at first): the milliseconds it may take, and until when. Without
/// frames there is one every two periods.
pub fn gpu_turn(seen: &mut u64) -> (f64, Instant) {
    if is_free() {
        return (LONGEST.as_secs_f64() * 1e3, Instant::now() + LONGEST);
    }
    if in_video() {
        std::thread::sleep(VIDEO_REST);
        return (VIDEO_TURN.as_secs_f64() * 1e3, Instant::now() + VIDEO_TURN);
    }
    let s = state();
    let period = s.period.min(LONGEST);
    let (s, timeout) = CHANGED.wait_timeout_while(s, period * 2, |s| s.frames == *seen).unwrap_or_else(|e| e.into_inner());
    if timeout.timed_out() {
        return (s.turn(), Instant::now() + period);
    }
    *seen = s.frames;
    let start = s.at.unwrap_or_else(Instant::now);
    drop(s);
    let took = finished(start, period.mul_f64(CLOSE));
    let mut s = state();
    s.seen.finished = s.seen.finished.max(took.as_secs_f64() * 1e3);
    s.finished(took.as_secs_f64() / period.as_secs_f64());
    (s.turn(), start + period.mul_f64(END))
}

/// Waits until the GPU has finished the last frame, begun at `start`, or for `limit`: how long it was at it.
/// The window's part counts from its commit, and not at all while that waits for the screen.
fn finished(start: Instant, limit: Duration) -> Duration {
    let Ok(metal) = crate::platform::mac::display::metal() else { return Duration::ZERO };
    let frame = FRAME.load(Ordering::Acquire);
    // SAFETY: waiting for a shared event's value.
    let reached = |event: &crate::platform::mac::display::Event| unsafe { event.waitUntilSignaledValue_timeoutMS(frame, 1) };
    while !reached(&metal.ready) {
        if start.elapsed() > limit {
            return start.elapsed();
        }
    }
    let game = start.elapsed();
    loop {
        let done = reached(&metal.done);
        let window = *WINDOW.lock().unwrap_or_else(|e| e.into_inner());
        let since = window.1.filter(|_| window.0 >= frame).map(|at| at.max(start).elapsed());
        match since {
            Some(since) if done || since > limit => return since.max(game),
            None if done || start.elapsed() > limit => return game,
            _ => {}
        }
    }
}

/// The frames so far while the model worked, those the screen has room for a second, and the milliseconds of the GPU's turn in one.
pub fn frames() -> u64 {
    state().frames
}

pub fn rate() -> f64 {
    1.0 / state().period.as_secs_f64()
}

pub fn turn() -> f64 {
    state().turn()
}

/// What decides the GPU's turn now, for the history: the parts of the frames of late. `-` where no game is played.
pub fn held_back() -> String {
    if is_free() || in_video() {
        return "-".into();
    }
    let s = state();
    let [slow, close, missed] = [s.slow, s.close, s.missed].map(|part| part * 100.0);
    format!("GPU past half {slow:.0}%, close to the next frame {close:.0}%, frames missed {missed:.0}%")
}

/// The frames since the last call, for the log.
pub fn seen() -> Seen {
    let mut s = state();
    let ms = |s: f64| s * 1e3;
    let seen = Seen { period: ms(s.period.as_secs_f64()), work: ms(s.work), room: s.turn(), ..s.seen };
    s.seen = Seen::default();
    seen
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The GPU's turn, as a part of the frame, after ten seconds at 120 a second whose frames the GPU finishes after `took`,
    /// one in `late` missing its refresh (0: none).
    fn after(took: f64, late: u32) -> f64 {
        let mut s = State::new();
        s.period = Duration::from_micros(8333);
        for i in 1..=1200 {
            let missed = late > 0 && i % late == 0;
            s.missed = lately(s.missed, missed, s.period.as_secs_f64());
            if missed {
                s.shrink(0.5);
            }
            s.finished(took);
        }
        s.room
    }

    #[test]
    fn the_gpus_turn() {
        assert_eq!(after(0.3, 0), END);
        // In the second half it stays as it is, close to the next frame it is the least of a game that holds its rate.
        assert_eq!(after(0.6, 0), State::new().room);
        assert_eq!(after(0.8, 0), HELD);
        // A game that doesn't hold its rate gets nearly all.
        assert!(after(0.8, 4) <= LEAST * 1.5 && after(0.6, 4) <= LEAST * 1.5);
    }
}
