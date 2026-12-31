//! Time: every clock the game can read, from one place, real or deterministic.
//!
//! The game's clocks (Runtime/Platform.md, "The deterministic clock"):
//! - `QueryPerformanceCounter` / `QueryPerformanceFrequency`: the game's own clock (seconds as
//!   counter / frequency); `timeGetTime` is only its fallback when the counter is
//!   missing, which never happens here;
//! - `GetSystemTimeAsFileTime`: the C runtime's `clock()`;
//! - `GetLocalTime`: time stamps in a debug log;
//! - `GetTickCount`. (`Sleep` is in threads.rs: it lets other threads run.)
//!
//! **Real** (the default): the Mac's clock.
//! **Deterministic** (`--deterministic`): a virtual clock, so two runs see exactly the same
//! times. It starts at 2000-01-01 00:00:00 (UTC, also as local time) and moves only when the
//! game looks: every reading moves it on by STEP after returning the time, and `Sleep(n)` moves
//! it on by n ms without waiting. A game loop that waits for time to pass still gets there,
//! and how far time moves depends only on what the game did, never on how fast the Mac is.

use bridge::windows::kernel32::FILETIME_1970;
use bridge::windows::WinCall;
use bridge::windows::types::SystemTime as WinSystemTime;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How far each reading moves the virtual clock on.
pub const STEP: Duration = Duration::from_millis(1);
/// The virtual clock's start, 2000-01-01 00:00:00 UTC, as seconds since 1970.
const VIRTUAL_START_1970: u64 = 946_684_800;
/// QueryPerformanceCounter counts microseconds.
const COUNTER_FREQUENCY: u64 = 1_000_000;
/// The screen refreshes 60 times a second: the rate the game's display mode reports (ddraw.rs),
/// the usual one for 640x480. The refreshes fall on multiples of 1/60 s since the start.
pub const REFRESH_HZ: u64 = 60;
/// The most `--refresh-rate` takes.
pub const MOST_REFRESH_HZ: u64 = 120;

pub struct Clock {
    deterministic: bool,
    /// Real: when the runtime started (zero of the counter and the tick count).
    started: Instant,
    /// Deterministic: time since the start.
    now: Duration,
    /// Real: the refreshes a second (`--refresh-rate`); deterministic, always REFRESH_HZ.
    refresh_hz: u64,
}

/// A calendar date and time (Windows' SYSTEMTIME without the day of the week name).
#[derive(Debug, PartialEq)]
pub struct Date {
    pub year: u16,
    pub month: u16,
    pub day_of_week: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub milliseconds: u16,
}

impl Clock {
    pub fn new(deterministic: bool, refresh_hz: u64) -> Clock {
        let refresh_hz = if deterministic { REFRESH_HZ } else { refresh_hz };
        Clock { deterministic, started: Instant::now(), now: Duration::ZERO, refresh_hz }
    }

    pub fn is_deterministic(&self) -> bool {
        self.deterministic
    }

    /// Deterministic: the virtual time now, to `rewind` to (None in real time).
    pub fn mark(&self) -> Option<Duration> {
        self.deterministic.then_some(self.now)
    }

    /// Deterministic: back to a time `mark` gave, as if the readings since had not been made
    /// (a picture drawn twice reads the clock as often as the first drawing did).
    pub fn rewind(&mut self, to: Option<Duration>) {
        if let (true, Some(t)) = (self.deterministic, to) {
            self.now = t;
        }
    }

    /// Time since the runtime started; in deterministic mode, moves the clock on by STEP.
    fn elapsed(&mut self) -> Duration {
        if self.deterministic {
            let t = self.now;
            self.now += STEP;
            t
        } else {
            self.started.elapsed()
        }
    }

    /// QueryPerformanceCounter: microseconds since the start.
    pub fn counter(&mut self) -> u64 {
        self.elapsed().as_micros() as u64
    }

    /// GetTickCount: milliseconds since the start (wraps after 49.7 days, as on Windows).
    pub fn ticks(&mut self) -> u32 {
        self.elapsed().as_millis() as u32
    }

    /// Wall-clock time as a duration since 1970 (UTC).
    fn wall(&mut self) -> Duration {
        if self.deterministic {
            Duration::from_secs(VIRTUAL_START_1970) + self.elapsed()
        } else {
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
        }
    }

    /// GetSystemTimeAsFileTime: 100 ns steps since 1601 (UTC).
    pub fn filetime(&mut self) -> u64 {
        self.wall().as_nanos() as u64 / 100 + FILETIME_1970
    }

    /// GetLocalTime: the date and time in the Mac's time zone (deterministic: UTC).
    pub fn local_time(&mut self) -> Date {
        let wall = self.wall();
        let offset = if self.deterministic { 0 } else { utc_offset(wall.as_secs() as i64) };
        date(wall.as_secs() as i64 + offset, wall.subsec_millis() as u16)
    }

    /// The time between two refreshes where no display paces the game.
    pub fn period(&self) -> Duration {
        Duration::from_secs(1) / self.rate() as u32
    }

    /// The refreshes a second now: fewer while the neural upscaler asks for it, as vsync.rs does with a display's.
    fn rate(&self) -> u64 {
        let most = if self.deterministic { None } else { crate::render::upscale_model::soon::frame_rate() };
        self.refresh_hz.min(most.map_or(u64::MAX, u64::from))
    }

    /// Waits for the screen's next refresh (Flip with DDFLIP_WAIT, ddraw.rs): really, or by moving
    /// the virtual clock to it. Returns the refresh's number and its time since the start.
    pub fn wait_for_refresh(&mut self) -> (u64, Duration) {
        let now = if self.deterministic { self.now } else { self.started.elapsed() };
        let (number, at) = next_refresh(now, self.rate());
        if self.deterministic {
            self.now = at;
        } else if let Some(left) = at.checked_sub(self.started.elapsed()) {
            std::thread::sleep(left);
        }
        (number, at)
    }

    /// Sleep(ms) of a single thread: waits (real) or moves the clock on (deterministic).
    /// The game's Sleep goes through threads.rs, which uses `now` and `wait_until`.
    #[cfg(test)]
    pub fn sleep(&mut self, ms: u32) {
        let t = self.now() + Duration::from_millis(ms as u64);
        self.wait_until(t);
    }

    /// A moment of the Mac's clock as time since the start (real runs: the display's refreshes).
    pub fn since_start(&self, t: Instant) -> Duration {
        t.saturating_duration_since(self.started)
    }

    /// Time since the start, without moving the virtual clock (threads.rs).
    pub fn now(&self) -> Duration {
        if self.deterministic { self.now } else { self.started.elapsed() }
    }

    /// Waits until time `t` since the start: really, or by moving the virtual clock there
    /// (threads.rs: a sleeping thread's wake-up).
    pub fn wait_until(&mut self, t: Duration) {
        if self.deterministic {
            self.now = self.now.max(t);
        } else if let Some(left) = t.checked_sub(self.started.elapsed()) {
            std::thread::sleep(left);
        }
    }
}

/// The first refresh after `t` (one exactly at `t` has passed): its number and time.
fn next_refresh(t: Duration, hz: u64) -> (u64, Duration) {
    let number = (t.as_nanos() * hz as u128 / 1_000_000_000) as u64 + 1;
    // Rounded up to whole nanoseconds, so that from a refresh's own time the next one is next.
    (number, Duration::from_nanos((number as u128 * 1_000_000_000).div_ceil(hz as u128) as u64))
}

/// The Mac's offset from UTC in seconds at time `t` (seconds since 1970), from the C library.
fn utc_offset(t: i64) -> i64 {
    /// macOS `struct tm`.
    #[repr(C)]
    struct Tm {
        sec: i32,
        min: i32,
        hour: i32,
        mday: i32,
        mon: i32,
        year: i32,
        wday: i32,
        yday: i32,
        isdst: i32,
        gmtoff: i64,
        zone: *const i8,
    }
    unsafe extern "C" {
        fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
    }
    let mut tm: Tm = unsafe { std::mem::zeroed() };
    if unsafe { localtime_r(&t, &mut tm) }.is_null() { 0 } else { tm.gmtoff }
}

/// The Mac's local date and time now, read without any clock of the game's: names of the port's
/// own files (battle replays), which must not move the virtual clock.
pub fn mac_local_time() -> Date {
    let wall = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    date(wall.as_secs() as i64 + utc_offset(wall.as_secs() as i64), wall.subsec_millis() as u16)
}

/// The calendar date of `t` seconds since 1970 (proleptic Gregorian calendar).
fn date(t: i64, milliseconds: u16) -> Date {
    let (days, secs) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // Days since 1970 to year/month/day (Howard Hinnant's civil_from_days).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + (month <= 2) as i64;
    Date {
        year: year as u16,
        month: month as u16,
        day_of_week: (days + 4).rem_euclid(7) as u16, // 1970-01-01 was a Thursday (4)
        day: day as u16,
        hour: (secs / 3600) as u16,
        minute: (secs / 60 % 60) as u16,
        second: (secs % 60) as u16,
        milliseconds,
    }
}

/// Runs the time function `name`. False if it isn't one of these.
pub fn call(c: &mut WinCall, name: &str) -> bool {
    let s = crate::state();
    let clock = &mut s.clock;
    let trace = s.trace;
    match name {
        "KERNEL32.DLL!QueryPerformanceFrequency" => {
            c.set_out(0, COUNTER_FREQUENCY);
            c.ret(1, 1)
        }
        "KERNEL32.DLL!QueryPerformanceCounter" => {
            let t = clock.counter();
            if trace {
                super::trace_line(format_args!("  QueryPerformanceCounter -> {t}"));
            }
            c.set_out(0, t);
            c.ret(1, 1)
        }
        "KERNEL32.DLL!GetTickCount" => {
            let t = clock.ticks();
            c.ret(0, t)
        }
        "KERNEL32.DLL!GetSystemTimeAsFileTime" => {
            let t = clock.filetime();
            if trace {
                eprintln!("  GetSystemTimeAsFileTime -> {t}");
            }
            c.set_out(0, t);
            c.ret(1, 0)
        }
        "KERNEL32.DLL!GetLocalTime" => {
            let d = clock.local_time();
            if let Some(t) = c.arg_at::<WinSystemTime>(0) {
                t.year().set(d.year);
                t.month().set(d.month);
                t.day_of_week().set(d.day_of_week);
                t.day().set(d.day);
                t.hour().set(d.hour);
                t.minute().set(d.minute);
                t.second().set(d.second);
                t.milliseconds().set(d.milliseconds);
            }
            c.ret(1, 0)
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refreshes() {
        // 60 a second, on multiples of 1/60 s (rounded up to the nanosecond): from 0 the next is
        // 16.667 ms, from 20 ms the second, from exactly the second one the third.
        assert_eq!(next_refresh(Duration::ZERO, 60), (1, Duration::from_nanos(16_666_667)));
        assert_eq!(next_refresh(Duration::from_millis(20), 60), (2, Duration::from_nanos(33_333_334)));
        assert_eq!(next_refresh(Duration::from_nanos(33_333_334), 60), (3, Duration::from_millis(50)));
        assert_eq!(next_refresh(Duration::from_secs(1), 60).0, 61);
        // Deterministic: Flip moves the virtual clock to the refresh.
        let mut c = Clock::new(true, REFRESH_HZ);
        c.sleep(5);
        assert_eq!(c.wait_for_refresh().0, 1);
        assert_eq!(c.counter(), 16_666); // microseconds
        assert_eq!(c.wait_for_refresh().0, 2);
        // With no time passing between flips, each still gets its own refresh.
        assert_eq!(c.wait_for_refresh().0, 3);
    }

    #[test]
    fn deterministic_time_moves_only_when_read() {
        let mut c = Clock::new(true, REFRESH_HZ);
        assert_eq!(c.filetime(), FILETIME_1970 + VIRTUAL_START_1970 * 10_000_000); // 2000-01-01
        assert_eq!(c.counter(), 1_000); // one reading later: 1 ms
        c.sleep(20);
        assert_eq!(c.ticks(), 22);
        let d = c.local_time();
        assert_eq!((d.year, d.month, d.day, d.day_of_week, d.hour, d.minute, d.second, d.milliseconds), (2000, 1, 1, 6, 0, 0, 0, 23));
        // A second clock sees exactly the same.
        let mut again = Clock::new(true, REFRESH_HZ);
        let first: Vec<u64> = (0..5).map(|_| c.counter()).collect();
        for _ in 0..4 {
            again.counter();
        }
        again.sleep(20);
        assert_eq!((0..5).map(|_| again.counter()).collect::<Vec<_>>(), first);
    }

    #[test]
    fn real_time_moves_by_itself() {
        let mut c = Clock::new(false, REFRESH_HZ);
        let a = c.counter();
        c.sleep(2);
        assert!(c.counter() >= a + 2_000);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        assert!(c.filetime() / 10_000_000 >= now + FILETIME_1970 / 10_000_000);
    }

    #[test]
    fn calendar_dates() {
        let d = date(0, 0);
        assert_eq!((d.year, d.month, d.day, d.day_of_week), (1970, 1, 1, 4));
        let d = date(951_782_400 + 3_661, 5); // 2000-02-29 01:01:01, a Tuesday
        assert_eq!((d.year, d.month, d.day, d.day_of_week, d.hour, d.minute, d.second, d.milliseconds), (2000, 2, 29, 2, 1, 1, 1, 5));
        let d = date(1_798_761_599, 0); // 2026-12-31 23:59:59, a Thursday
        assert_eq!((d.year, d.month, d.day, d.day_of_week, d.hour, d.minute, d.second), (2026, 12, 31, 4, 23, 59, 59));
    }
}
