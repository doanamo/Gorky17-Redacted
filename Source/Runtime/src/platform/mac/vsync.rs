//! vsync.rs: the game's `Flip` paced by the display's own refreshes.
//!
//! On Windows the game's `Flip` (with `DDFLIP_WAIT`) waited for the monitor's next refresh, so it
//! drew one frame per refresh. A 60 Hz timer (clock.rs, `wait_for_refresh`) knows nothing of the
//! real display: a 120 Hz display shows every frame twice, and the timer drifts against the
//! display's own refreshes, so a frame now and then comes a refresh late (a small hitch).
//!
//! **Instead** a display link (`CADisplayLink`, from the window's view: macOS 14 and later) calls us
//! on the main thread at every refresh of the display the window is on, at its own rate, and
//! follows the window to another display. Each call counts one refresh and wakes the game
//! thread, whose `Flip` waits for the next one (`wait`).
//!
//! **Fallback to the timer:** when no refreshes come (no display link, a hidden or minimised
//! window, `--background`), `wait` returns None and `Flip` uses the timer. That is
//! decided at once if the last refresh is older than `QUIET`, and a wait that gets no refresh
//! within `QUIET` gives up too, so the game never hangs on the display. Deterministic runs
//! always use the timer's virtual clock (the tests' frames), and `--no-vsync` keeps the timer
//! (60 frames a second).
//!
//! **Power** (`wanted_rate`): the display link's `preferredFrameRateRange` asks for 30 refreshes a
//! second in Low Power Mode (the Mac's setting, or `--low-power`), 60 on battery in the standard
//! mode, and at most 120 (`MAX_FPS`) on AC power, so a ProMotion display may run at 30 or 60 Hz
//! itself. Low Power Mode and the power source (IOKit, `on_ac_power`) are looked at about once a
//! second on the main thread (`look_at_power`), so a change takes effect while playing.
//!
//! **The menus** (the game's screen 3, the main menu and the Escape menu, and 0, the start-up
//! before it): at most 60 frames a second (30 in Low Power Mode), as playing draws no more;
//! `Flip` says which screen it is (`set_menu`), the next refresh asks the link. Only the rate:
//! multisampling and the filter stay as they are (`low_power_active` is not affected).
//!
//! **The neural upscaler** may ask for at most 60 or 30 until all is upscaled (`neural-upscaler-frame-rate`, soon.rs).

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{class, declare_class, msg_send, msg_send_id, mutability, sel, ClassType, DeclaredClass};
use objc2_foundation::NSRunLoopCommonModes;
use objc2_quartz_core::CAFrameRateRange;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// No refresh for this long: the display isn't pacing us; use the timer.
const QUIET: Duration = Duration::from_millis(50);

struct Refreshes {
    /// Refreshes counted since the start.
    count: u64,
    /// When the last one was, as the display link says (its `timestamp`): evenly spaced, unlike
    /// when the game thread wakes up.
    last: Option<Instant>,
    /// The display's time between refreshes, as the display link reported it last.
    interval: Duration,
}

static REFRESHES: Mutex<Refreshes> = Mutex::new(Refreshes { count: 0, last: None, interval: Duration::ZERO });
static WAKE: Condvar = Condvar::new();

/// A refresh (main thread, from the display link) at `at`: counted, and the game thread woken.
fn refresh(interval: Duration, at: Instant) {
    let mut r = REFRESHES.lock().unwrap();
    if r.count == 0 {
        eprintln!("gorky17: display link: first refresh ({:.0} Hz)", if interval.is_zero() { 0.0 } else { 1.0 / interval.as_secs_f64() });
    }
    r.count += 1;
    r.last = Some(at);
    if !interval.is_zero() {
        r.interval = interval;
    }
    WAKE.notify_all();
}

/// Flip (the game thread): waits for the display's next refresh and returns its number and
/// when it was, or None if the display isn't pacing us (the caller uses the timer then). Says
/// when that changes.
pub fn wait() -> Option<(u64, Instant)> {
    let got = wait_quietly();
    if PACED.swap(got.is_some(), Ordering::Relaxed) != got.is_some() {
        match got {
            Some(_) => eprintln!("gorky17: frames paced by the display ({:.0} Hz)", rate()),
            None => eprintln!("gorky17: frames paced by a 60 Hz timer (no refreshes from the display)"),
        }
    }
    got
}

/// Whether the last `wait` was paced by the display.
static PACED: AtomicBool = AtomicBool::new(false);

fn wait_quietly() -> Option<(u64, Instant)> {
    let r = REFRESHES.lock().unwrap();
    if r.last.is_none_or(|t| t.elapsed() > QUIET) {
        return None;
    }
    let start = r.count;
    let (r, timeout) = WAKE.wait_timeout_while(r, QUIET, |r| r.count == start).unwrap();
    match r.last {
        Some(at) if !timeout.timed_out() => Some((r.count, at)),
        _ => None,
    }
}

/// The time between two refreshes of the display as last seen (0 if not known).
pub fn interval() -> Duration {
    REFRESHES.lock().unwrap().interval
}

/// The display's refresh rate in hertz as last seen (0 if not known), for messages.
pub fn rate() -> f64 {
    let r = REFRESHES.lock().unwrap();
    if r.interval.is_zero() { 0.0 } else { 1.0 / r.interval.as_secs_f64() }
}

/// `--low-power` (main.rs): 60 frames a second as in Low Power Mode, whatever the Mac's setting.
pub static FORCE_LOW_POWER: AtomicBool = AtomicBool::new(false);
/// Whether the display link is now asked for 60 a second (main thread).
static CAPPED: AtomicBool = AtomicBool::new(false);
/// The game is in a menu (Flip, the game thread): at most 60 frames a second.
static IN_MENU: AtomicBool = AtomicBool::new(false);

/// Flip (trap.rs `game_frame`, the game thread): whether the game's screen is a menu. The link's
/// rate follows at the next refresh.
pub fn set_menu(menu: bool) {
    IN_MENU.store(menu, Ordering::Relaxed);
}

/// The display link's rate: 10 a second in the background; else by power: 30 in Low Power Mode,
/// 60 on battery, at most 120 on AC power (a 60 Hz display still gets its 60). Menus: at most 60. `most`: what the neural upscaler asks for.
fn wanted_rate(background: bool, low_power: bool, on_ac: bool, menu: bool, most: Option<u32>) -> u32 {
    let power = if low_power {
        LOW_POWER_FPS
    } else if on_ac {
        MAX_FPS
    } else {
        BATTERY_FPS
    };
    let power = power.min(most.unwrap_or(u32::MAX));
    if background {
        BACKGROUND_FPS
    } else if menu {
        power.min(BATTERY_FPS)
    } else {
        power
    }
}

/// Most frames a second in Low Power Mode.
const LOW_POWER_FPS: u32 = 30;
/// Most frames a second on battery in the standard power mode.
const BATTERY_FPS: u32 = 60;
/// Most frames a second on AC power in the standard power mode.
const MAX_FPS: u32 = 120;

/// Whether the Mac runs on AC power (as last looked at; a Mac without a battery always does).
static ON_AC: AtomicBool = AtomicBool::new(true);
/// `--on-battery` (main.rs): the renderer draws as on battery whatever the power source
/// (`on_battery`), for testing; the frame rate still follows the real one.
pub static FORCE_BATTERY: AtomicBool = AtomicBool::new(false);

/// Whether the game runs on battery (as last looked at, or `--on-battery`): render/renderer.rs
/// then multisamples at most `battery-msaa` times.
pub fn on_battery() -> bool {
    FORCE_BATTERY.load(Ordering::Relaxed) || !ON_AC.load(Ordering::Relaxed)
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> *const std::ffi::c_void;
    fn IOPSGetProvidingPowerSourceType(snapshot: *const std::ffi::c_void) -> *const std::ffi::c_void;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: *const std::ffi::c_void);
    fn CFStringGetCString(s: *const std::ffi::c_void, buffer: *mut std::ffi::c_char, size: isize, encoding: u32) -> u8;
}

/// Whether the Mac's power source is AC power (IOKit: "AC Power"; the other answers are "Battery
/// Power" and "UPS Power"). Unknown counts as AC.
fn on_ac_power() -> bool {
    // SAFETY: IOPowerSources' documented calls: the snapshot is ours to release, the string it
    // yields belongs to it and is read before the release.
    unsafe {
        let info = IOPSCopyPowerSourcesInfo();
        if info.is_null() {
            return true;
        }
        let kind = IOPSGetProvidingPowerSourceType(info);
        let mut buffer = [0u8; 32];
        let ac = if kind.is_null() {
            true
        } else if CFStringGetCString(kind, buffer.as_mut_ptr().cast(), buffer.len() as isize, 0x0800_0100) != 0 {
            buffer.starts_with(b"AC Power\0")
        } else {
            true
        };
        CFRelease(info);
        ac
    }
}

/// Refreshes since the last look at the power mode.
static SINCE_LOOK: AtomicU32 = AtomicU32::new(0);
/// Refreshes between two looks at the power mode (about a second at 60 to 120 Hz).
const LOOK_EVERY: u32 = 90;

/// Whether Low Power Mode is in force for the game (the display link asked for 60 a second, or
/// `--low-power`): render/renderer.rs then also draws without multisampling.
pub fn low_power_active() -> bool {
    FORCE_LOW_POWER.load(Ordering::Relaxed) || CAPPED.load(Ordering::Relaxed)
}

/// Whether the game should draw at most 30 frames a second: the Mac's Low Power Mode is on (or
/// `--low-power`).
fn low_power() -> bool {
    // SAFETY: NSProcessInfo's documented class method and property (macOS 12).
    FORCE_LOW_POWER.load(Ordering::Relaxed) || unsafe {
        let info: Retained<AnyObject> = msg_send_id![class!(NSProcessInfo), processInfo];
        msg_send![&info, isLowPowerModeEnabled]
    }
}

/// The frame rate asked of the display link now (0: the display's own).
static ASKED: AtomicU32 = AtomicU32::new(u32::MAX);
/// Frames a second while the window is visible but not the active one.
const BACKGROUND_FPS: u32 = 10;
/// `--no-background-limit`: no slowing down in the background.
pub static NO_BACKGROUND_SLOWDOWN: AtomicBool = AtomicBool::new(false);

fn slow_background() -> bool {
    !NO_BACKGROUND_SLOWDOWN.load(Ordering::Relaxed) && crate::platform::mac::window::in_background()
}

/// Flip (the game thread): in the background, waits until 1/10 s after the last flip, in short
/// steps so that coming back to the front is noticed at once. The game's ticks go on at 30 a
/// second regardless (they run between flips, `main_loop`), so only the drawing is slower.
pub fn background_pause() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let gap = Duration::from_millis(1000 / BACKGROUND_FPS as u64);
    let mut last = LAST.lock().unwrap();
    while slow_background() {
        let Some(left) = last.and_then(|t| gap.checked_sub(t.elapsed())) else { break };
        std::thread::sleep(left.min(Duration::from_millis(10)));
    }
    *last = Some(Instant::now());
}

/// The display link's rate set from the power mode, the window and the game's screen (main
/// thread): `wanted_rate`. `first`: set it even if
/// nothing changed. The power mode is asked about once in LOOK_EVERY refreshes.
fn look_at_power(link: &AnyObject, first: bool) {
    if first || SINCE_LOOK.load(Ordering::Relaxed) == 0 {
        ON_AC.store(on_ac_power(), Ordering::Relaxed);
        CAPPED.store(low_power(), Ordering::Relaxed);
    }
    let capped = CAPPED.load(Ordering::Relaxed);
    let on_ac = ON_AC.load(Ordering::Relaxed);
    let menu = IN_MENU.load(Ordering::Relaxed);
    let most = crate::render::upscale_model::soon::frame_rate();
    let want = wanted_rate(slow_background(), capped, on_ac, menu, most);
    if !first && want == ASKED.load(Ordering::Relaxed) {
        return;
    }
    ASKED.store(want, Ordering::Relaxed);
    // Playing on AC power may run anywhere from 60 to the cap (a 60 Hz display stays at its 60); the other
    // rates are fixed.
    let f = want as f32;
    let minimum = if want == MAX_FPS { 60.0 } else { f };
    let range = CAFrameRateRange { minimum, maximum: f, preferred: f };
    // SAFETY: CADisplayLink's documented property (macOS 14), set on the main thread.
    unsafe {
        let _: () = msg_send![link, setPreferredFrameRateRange: range];
    }
    if want == BACKGROUND_FPS {
        eprintln!("gorky17: window in the background: {BACKGROUND_FPS} frames a second");
    } else if capped {
        eprintln!("gorky17: Low Power Mode: at most {LOW_POWER_FPS} frames a second");
    } else if menu {
        eprintln!("gorky17: menu: at most {want} frames a second");
    } else if most == Some(want) {
        eprintln!("gorky17: until all assets are upscaled: at most {want} frames a second");
    } else if !first {
        eprintln!("gorky17: {} at most {want} frames a second", if on_ac { "on AC power:" } else { "on battery:" });
    }
}

declare_class!(
    /// The display link's target: an Objective-C object whose `refresh:` it calls.
    struct Target;

    // SAFETY: NSObject has no subclassing requirements; no ivars to mutate; no Drop.
    unsafe impl ClassType for Target {
        type Super = NSObject;
        type Mutability = mutability::InteriorMutable;
        const NAME: &'static str = "Gorky17RefreshTarget";
    }

    impl DeclaredClass for Target {}

    unsafe impl Target {
        #[method(refresh:)]
        fn refresh(&self, link: &AnyObject) {
            // SAFETY: CADisplayLink's documented properties (seconds, host time).
            let (now, next): (f64, f64) = unsafe { (msg_send![link, timestamp], msg_send![link, targetTimestamp]) };
            // How long ago the refresh was, and so when on Rust's clock (both count the Mac's
            // host time).
            // SAFETY: QuartzCore's clock, the display link's time base.
            let late = Duration::try_from_secs_f64(unsafe { CACurrentMediaTime() } - now).unwrap_or_default();
            let at = Instant::now().checked_sub(late).unwrap_or_else(Instant::now);
            if crate::testing::pacing::enabled() {
                crate::testing::pacing::refresh(late);
            }
            refresh(Duration::try_from_secs_f64(next - now).unwrap_or_default(), at);
            let n = SINCE_LOOK.fetch_add(1, Ordering::Relaxed) + 1;
            SINCE_LOOK.store(if n >= LOOK_EVERY { 0 } else { n }, Ordering::Relaxed);
            look_at_power(link, false);
        }
    }
);

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {
    fn CACurrentMediaTime() -> f64;
}

impl Target {
    fn new() -> Retained<Target> {
        let this: Allocated<Target> = Target::alloc();
        // SAFETY: NSObject's init on a freshly allocated object of our class.
        unsafe { msg_send_id![super(this.set_ivars(())), init] }
    }
}

/// The running display link and its target, kept as long as the window (display.rs).
pub struct Link {
    link: Retained<AnyObject>,
    _target: Retained<Target>,
}

impl Link {
    /// A display link for `view` (the window's NSView; main thread), running on the main run
    /// loop in all its common modes (so it also runs while the window is resized). None (with a
    /// message) where macOS has no view display links (before macOS 14): `Flip` uses the timer.
    pub fn start(view: *mut AnyObject) -> Option<Link> {
        let target = Target::new();
        // SAFETY: the view is the window's live NSView, on the main thread; NSView's
        // displayLinkWithTarget:selector: (macOS 14) and CADisplayLink's addToRunLoop:forMode:.
        // The mode must be Foundation's own NSRunLoopCommonModes object: CoreFoundation knows the
        // common modes by that object, not by its text, and a string with the same text is a
        // mode of its own that never runs (no refreshes at all).
        unsafe {
            let can: bool = msg_send![view, respondsToSelector: sel!(displayLinkWithTarget:selector:)];
            if !can {
                eprintln!("gorky17: no display link on this macOS; frames paced by a 60 Hz timer");
                return None;
            }
            let link: Option<Retained<AnyObject>> = msg_send_id![view, displayLinkWithTarget: &*target, selector: sel!(refresh:)];
            let Some(link) = link else {
                eprintln!("gorky17: the window gave no display link; frames paced by a 60 Hz timer");
                return None;
            };
            let run_loop: Retained<AnyObject> = msg_send_id![class!(NSRunLoop), mainRunLoop];
            let _: () = msg_send![&link, addToRunLoop: &*run_loop, forMode: NSRunLoopCommonModes];
            eprintln!("gorky17: display link started");
            look_at_power(&link, true);
            Some(Link { link, _target: target })
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // SAFETY: CADisplayLink's invalidate, on the main thread that owns the window.
        unsafe {
            let _: () = msg_send![&self.link, invalidate];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_at_60_a_second() {
        assert_eq!(wanted_rate(false, false, true, false, None), 120, "AC power: at most 120");
        assert_eq!(wanted_rate(false, false, false, false, None), 60, "battery");
        assert_eq!(wanted_rate(false, true, true, false, None), 30, "Low Power Mode wins over AC");
        assert_eq!(wanted_rate(false, false, true, true, None), 60, "menu on AC");
        assert_eq!(wanted_rate(false, true, false, true, None), 30, "menu in Low Power Mode");
        assert_eq!(wanted_rate(true, false, true, true, None), BACKGROUND_FPS, "background wins");
        assert_eq!(wanted_rate(false, false, true, false, Some(60)), 60, "until all assets are upscaled");
        assert_eq!(wanted_rate(false, true, true, false, Some(60)), 30, "Low Power Mode wins over the upscaler's");
    }

    #[test]
    fn waits_for_the_next_refresh_or_gives_up() {
        // No refresh yet: the timer at once.
        let start = Instant::now();
        assert_eq!(wait(), None);
        assert!(start.elapsed() < QUIET);
        // Refreshes every 8 ms on another thread: the wait ends at the next one.
        refresh(Duration::from_micros(8333), Instant::now());
        let ticker = std::thread::spawn(|| {
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(8));
                refresh(Duration::from_micros(8333), Instant::now());
            }
        });
        let before = REFRESHES.lock().unwrap().count;
        let (got, at) = wait().expect("a refresh");
        assert!(got > before);
        assert!(at.elapsed() < Duration::from_millis(20), "the refresh's time");
        assert!((rate() - 120.0).abs() < 0.1);
        ticker.join().unwrap();
        // The refreshes stopped: after QUIET, the timer again.
        std::thread::sleep(QUIET + Duration::from_millis(10));
        assert_eq!(wait(), None);
    }
}
