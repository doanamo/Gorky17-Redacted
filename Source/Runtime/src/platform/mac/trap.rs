//! Keeps the Mac's cursor inside the game's window while the game is being played.
//!
//! Why: the game scrolls the camera when the mouse touches the picture's edge. In a window the
//! mouse leaves it before it reaches the edge pixel (or just past it), and the camera stops. The
//! original game confined the cursor itself (`ClipCursor`, in windowed mode too); here the
//! window does it.
//!
//! **When it holds:** the window is the active one, the game is not in a menu, and `--no-confine-cursor`
//! was not given. The game's *screen* number (`program::CURRENT_SCREEN`) says where it is: **3 is
//! both the main menu and the in-game menu** (Escape: resume, load, save, options, exit), so the
//! cursor is free there: the window can be moved, resized, left, and the menu's own entries are
//! all inside it anyway. 0 is the start-up before the first menu. **2 is the inventory**, where no edge
//! scrolls anything: free too, over the location beside it. Everything else (the game, loading) holds it.
//! Leaving the window with Cmd+Tab (or any focus change) releases it at once; so does Mission Control
//! (`mission_control_showing`), which does not change the window's focus.
//!
//! **How:** a winit window gets no events once the mouse has left it, and macOS has no "confine"
//! mode (winit's `Confined` is not supported there), so a thread looks at the mouse once per
//! display refresh while the cursor must be held, and moves it back to the nearest point inside
//! the window's content area (`CGWarpMouseCursorPosition`, thread safe), the part of it the game's
//! picture covers (`picture_rect`: not the black bars beside a 4:3 picture in a wide window). The
//! window sends its content area (`set_bounds`) whenever it moves, resizes or changes screen.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

/// The start-up's screen number (before the main menu first shows).
const START_SCREEN: u32 = 0;

/// `--no-confine-cursor`: never hold the cursor (set before the window opens).
pub static DISABLED: AtomicBool = AtomicBool::new(false);
/// The game says the cursor should be held (it is playing, not in a menu).
static WANTED: AtomicBool = AtomicBool::new(false);
/// The window's content area in screen points, top left origin, as f32 bits (x and y, width and
/// height). Width 0: no window yet.
static BOUNDS_XY: AtomicU64 = AtomicU64::new(0);
static BOUNDS_WH: AtomicU64 = AtomicU64::new(0);
/// The refresh rate of the window's display in millihertz (60000 until known): the mouse is
/// checked once per refresh.
static REFRESH_MILLIHERTZ: AtomicU32 = AtomicU32::new(60_000);
static STARTED: OnceLock<()> = OnceLock::new();

/// How far inside the window's edge the cursor is kept, in points. On the edge row itself the
/// Mac shows its arrow (the cursor is outside the window's cursor area), and the cursor would
/// flicker between ours and the arrow; a few points in, it never touches the edge. The window
/// reports mouse points within `INSET + 1` of an edge as the picture's edge (window.rs), so the
/// camera still scrolls.
pub const INSET: f64 = 6.0;

/// A rectangle in points: left, top, width, height.
type Rect = (f64, f64, f64, f64);

/// Whether the game's screen is a menu, or the start-up before the first.
fn menu(screen: u32) -> bool {
    screen == bridge::program::SCREEN_MENU || screen == START_SCREEN
}

/// Whether the game's screen is one where the cursor is held.
pub fn holds_on_screen(screen: u32) -> bool {
    !menu(screen) && screen != bridge::program::SCREEN_INVENTORY
}

/// Whether the cursor is being held now (the game wants it, the trap is on).
pub fn holding() -> bool {
    WANTED.load(Ordering::Relaxed) && !DISABLED.load(Ordering::Relaxed) && !crate::platform::mac::window::background()
}

/// Flip (ddraw.rs, the game thread): the game's screen may have changed.
pub fn game_frame() {
    let screen = bridge::program::CURRENT_SCREEN.get();
    WANTED.store(holds_on_screen(screen), Ordering::Relaxed);
    crate::platform::mac::vsync::set_menu(menu(screen)); // the menus (and the start-up) draw at most 60 a second
}

/// The display the window is on refreshes at this rate (millihertz; None or 0: not known, 60 Hz).
pub fn set_refresh(millihertz: Option<u32>) {
    REFRESH_MILLIHERTZ.store(millihertz.filter(|&m| m > 0).unwrap_or(60_000), Ordering::Relaxed);
}

/// The time between two looks at the mouse: one display refresh.
pub fn interval(millihertz: u32) -> Duration {
    Duration::from_micros(1_000_000_000 / millihertz.max(1) as u64)
}

/// The window's content area changed (the main thread). `x`, `y`, `width`, `height` in points,
/// in the screen's coordinates with the origin at the top left of the main screen.
pub fn set_bounds(x: f64, y: f64, width: f64, height: f64) {
    store_bounds(x, y, width, height);
    start();
}

fn store_bounds(x: f64, y: f64, width: f64, height: f64) {
    let pack = |a: f64, b: f64| ((a as f32).to_bits() as u64) << 32 | (b as f32).to_bits() as u64;
    BOUNDS_XY.store(pack(x, y), Ordering::Relaxed);
    BOUNDS_WH.store(pack(width, height), Ordering::Relaxed);
}

fn bounds() -> Option<Rect> {
    let unpack = |v: u64| (f32::from_bits((v >> 32) as u32) as f64, f32::from_bits(v as u32) as f64);
    let (x, y) = unpack(BOUNDS_XY.load(Ordering::Relaxed));
    let (w, h) = unpack(BOUNDS_WH.load(Ordering::Relaxed));
    (w > 0.0 && h > 0.0).then_some((x, y, w, h))
}

/// The part of the content area `rect` that shows the game's picture (display.rs,
/// `fit_picture`: the frame last shown, 640 or wider), without the black bars beside or above it:
/// the cursor stays on the picture, whose edges scroll the camera (the original's look in a wide
/// window, a 4:3 picture in full screen).
fn picture_rect((x, y, w, h): Rect) -> Rect {
    let (fx, fy, fw, fh) = crate::platform::mac::display::fit_picture(crate::platform::mac::display::shown_width(), w.round() as u32, h.round() as u32);
    (x + fx as f64, y + fy as f64, fw as f64, fh as f64)
}

/// Where the mouse at `(x, y)` must go to be inside `rect` (its last point, a point inside the
/// content area, not on the border), or None when it already is.
pub fn clamp(x: f64, y: f64, rect: Rect) -> Option<(f64, f64)> {
    let (left, top, width, height) = rect;
    // The kept area is the window's inside, `INSET` points from every edge (the last point of
    // it is `INSET` before the far edge); a window too small for that keeps its middle.
    let (lo_x, hi_x) = ((left + INSET).min(left + width / 2.0), (left + width - INSET).max(left + width / 2.0));
    let (lo_y, hi_y) = ((top + INSET).min(top + height / 2.0), (top + height - INSET).max(top + height / 2.0));
    let nx = x.clamp(lo_x, hi_x);
    let ny = y.clamp(lo_y, hi_y);
    (nx != x || ny != y).then_some((nx, ny))
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreate(source: *const std::ffi::c_void) -> *mut std::ffi::c_void;
    fn CGEventGetLocation(event: *const std::ffi::c_void) -> CGPoint;
    fn CGWarpMouseCursorPosition(point: CGPoint) -> i32;
    fn CGSetLocalEventsSuppressionInterval(seconds: f64) -> i32;
}
#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> *const std::ffi::c_void;
    fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    static kCGWindowOwnerName: *const std::ffi::c_void;
    static kCGWindowLayer: *const std::ffi::c_void;
    static kCGWindowBounds: *const std::ffi::c_void;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: *const std::ffi::c_void);
    fn CFArrayGetCount(array: *const std::ffi::c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const std::ffi::c_void, index: isize) -> *const std::ffi::c_void;
    fn CFDictionaryGetValue(dict: *const std::ffi::c_void, key: *const std::ffi::c_void) -> *const std::ffi::c_void;
    fn CFStringCreateWithCString(alloc: *const std::ffi::c_void, s: *const std::ffi::c_char, encoding: u32) -> *const std::ffi::c_void;
    fn CFStringGetCString(s: *const std::ffi::c_void, buf: *mut std::ffi::c_char, size: isize, encoding: u32) -> u8;
    fn CFNumberGetValue(number: *const std::ffi::c_void, kind: i32, out: *mut std::ffi::c_void) -> u8;
}

const UTF8: u32 = 0x0800_0100;
const ON_SCREEN_ONLY: u32 = 1;

/// Whether Mission Control (or App Exposé) is showing. Our window keeps its focus then, so no
/// focus event releases the cursor; but the system draws a full-width window of the Dock or the
/// WindowManager above all normal windows (layer > 0), e.g. the "Spaces Bar", which no ordinary
/// state of the desktop has (the Dock bar itself is much narrower).
fn mission_control_showing() -> bool {
    unsafe {
        // The narrowest display: a full-width window must be at least 90 % of it.
        let mut ids = [0u32; 16];
        let mut n = 0u32;
        CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n);
        let narrowest = ids[..n as usize].iter().map(|&d| CGDisplayBounds(d).width).fold(f64::MAX, f64::min);
        if narrowest == f64::MAX {
            return false;
        }
        let list = CGWindowListCopyWindowInfo(ON_SCREEN_ONLY, 0);
        if list.is_null() {
            return false;
        }
        let width_key = CFStringCreateWithCString(std::ptr::null(), c"Width".as_ptr(), UTF8);
        let mut found = false;
        for i in 0..CFArrayGetCount(list) {
            let w = CFArrayGetValueAtIndex(list, i);
            let (mut layer, mut width) = (0i32, 0f64);
            let l = CFDictionaryGetValue(w, kCGWindowLayer);
            let b = CFDictionaryGetValue(w, kCGWindowBounds);
            let o = CFDictionaryGetValue(w, kCGWindowOwnerName);
            if l.is_null() || b.is_null() || o.is_null() {
                continue;
            }
            CFNumberGetValue(l, 3, &mut layer as *mut i32 as *mut _); // kCFNumberSInt32Type
            let wv = CFDictionaryGetValue(b, width_key);
            if wv.is_null() {
                continue;
            }
            CFNumberGetValue(wv, 6, &mut width as *mut f64 as *mut _); // kCFNumberFloat64Type
            let mut name = [0 as std::ffi::c_char; 32];
            if CFStringGetCString(o, name.as_mut_ptr(), 32, UTF8) == 0 {
                continue;
            }
            let name = std::ffi::CStr::from_ptr(name.as_ptr());
            if layer > 0 && width >= narrowest * 0.9 && (name == c"Dock" || name == c"WindowManager") {
                found = true;
                break;
            }
        }
        CFRelease(width_key);
        CFRelease(list);
        found
    }
}

/// The mouse's point on the screen (points, top left origin).
fn mouse() -> Option<(f64, f64)> {
    unsafe {
        let event = CGEventCreate(std::ptr::null());
        if event.is_null() {
            return None;
        }
        let p = CGEventGetLocation(event);
        CFRelease(event);
        Some((p.x, p.y))
    }
}

/// Starts the watching thread once, when the first window area is known.
fn start() {
    if DISABLED.load(Ordering::Relaxed) || crate::platform::mac::window::background() {
        return;
    }
    STARTED.get_or_init(|| {
        std::thread::Builder::new()
            .name("cursor-trap".into())
            .spawn(|| {
                // After a warp the Mac ignores the mouse for a quarter of a second unless told not to.
                unsafe { CGSetLocalEventsSuppressionInterval(0.0) };
                loop {
                    if WANTED.load(Ordering::Relaxed) && crate::platform::mac::window::focused() {
                        if let (Some(rect), Some((x, y))) = (bounds().map(picture_rect), mouse()) {
                            // Only looked up when a warp is due, so the system's window list is not read every refresh.
                            if let Some((nx, ny)) = clamp(x, y, rect).filter(|_| !mission_control_showing()) {
                                unsafe { CGWarpMouseCursorPosition(CGPoint { x: nx, y: ny }) };
                            }
                        }
                    }
                    std::thread::sleep(interval(REFRESH_MILLIHERTZ.load(Ordering::Relaxed)));
                }
            })
            .expect("cannot start the cursor trap thread");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_and_the_start_release_the_cursor() {
        assert!(!holds_on_screen(3), "main menu and in-game menu");
        assert!(!holds_on_screen(0), "start-up");
        assert!(holds_on_screen(1), "the game");
        assert!(!holds_on_screen(2), "the inventory");
        assert!(holds_on_screen(6), "loading");
    }

    #[test]
    fn the_mouse_is_put_back_inside_the_edge() {
        let rect = (100.0, 50.0, 640.0, 480.0);
        // Inside the margin (6 points from each edge): nothing to do.
        assert_eq!(clamp(300.0, 200.0, rect), None);
        assert_eq!(clamp(106.0, 56.0, rect), None);
        assert_eq!(clamp(734.0, 524.0, rect), None);
        // On the edge, in the margin or outside: back to the margin's inner line.
        assert_eq!(clamp(100.0, 200.0, rect), Some((106.0, 200.0)));
        assert_eq!(clamp(90.0, 200.0, rect), Some((106.0, 200.0)));
        assert_eq!(clamp(739.0, 200.0, rect), Some((734.0, 200.0)));
        assert_eq!(clamp(800.0, 200.0, rect), Some((734.0, 200.0)));
        assert_eq!(clamp(300.0, 10.0, rect), Some((300.0, 56.0)));
        assert_eq!(clamp(300.0, 900.0, rect), Some((300.0, 524.0)));
        assert_eq!(clamp(-20.0, 900.0, rect), Some((106.0, 524.0)));
        // A window smaller than the margins keeps the middle.
        assert_eq!(clamp(0.0, 0.0, (10.0, 10.0, 4.0, 4.0)), Some((12.0, 12.0)));
    }

    #[test]
    fn the_check_interval_is_one_refresh() {
        assert_eq!(interval(60_000), Duration::from_micros(16_666));
        assert_eq!(interval(120_000), Duration::from_micros(8_333));
        assert_eq!(interval(59_940), Duration::from_micros(16_683));
    }

    /// A 4:3 picture (the default shown width, 640) in a 16:9 full screen: the cursor is held
    /// on the picture, not on the bars beside it.
    #[test]
    fn the_picture_not_the_bars() {
        assert_eq!(picture_rect((100.0, 25.0, 1920.0, 1080.0)), (100.0 + 240.0, 25.0, 1440.0, 1080.0));
        assert_eq!(picture_rect((0.0, 0.0, 1280.0, 960.0)), (0.0, 0.0, 1280.0, 960.0));
    }

    #[test]
    fn bounds_survive_packing() {
        store_bounds(-1440.5, 25.0, 1280.0, 960.0);
        assert_eq!(bounds(), Some((-1440.5, 25.0, 1280.0, 960.0)));
    }
}
