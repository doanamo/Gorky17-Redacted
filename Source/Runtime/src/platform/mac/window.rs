//! The Mac window, with winit, the way winit wants it: its event loop owns the main thread
//! (macOS requires window work there), and the game runs on a thread of its own.
//!
//! - The **main thread** runs `EventLoop::run_app` (`App` below). It creates and shows the
//!   window when the game asks, and turns what happens to the window (closing, focus) into
//!   events for the game.
//! - The **game thread** runs the recompiled game (`main.rs`). Its window functions (USER32,
//!   `user32.rs`) send *requests* to the main thread through winit's `EventLoopProxy`, and wait
//!   for an answer where Windows would return one. It reads the window's *events* from a queue
//!   whenever the game looks for messages (`PeekMessageA`), the way the game's own loop
//!   (`f_00403d00`) expects.
//!
//! The game never runs inside a winit callback and winit never waits for the game.
//!
//! The window can be resized, locked to 4:3 (`set_aspect`), so the picture fills it without bars;
//! the windowed width and position are remembered in `Saves/Registry.ini` (`remember_geometry`); in full screen the lock is lifted and the picture keeps its 640×480 pixels and 4:3 shape inside it
//! (display.rs, `fit`). **Full screen:** the window's green button, Ctrl+Cmd+F (the Mac's usual
//! keys, handled here and not passed to the game), or `--fullscreen` at start. Whether the window
//! was in full screen is remembered too (`remember_fullscreen`, our `fullscreen` setting), so the
//! next start opens the same way; `--windowed` starts in a window anyway.
//!
//! **The cursor** (cursor.rs): normally the Mac's own, with the game's picture, scaled like the
//! picture (`set_cursor`); the game's requests to show or hide the system cursor are then
//! ignored, winit's cursor stays hidden and ours is set over it on every mouse move.
//!
//! **Holding the cursor** (trap.rs): while the window is active and the game is not in a menu
//! the Mac's cursor cannot leave the window, so the camera scrolls at the picture's edges; this
//! file tells it where the window's content area is (`publish_bounds`). `--no-confine-cursor` turns it off.
//!
//! **`--background`** (for repros and tests): the program never takes focus or shows its
//! window (no Dock icon either); the game runs as if its window were active, without the Mac's
//! input and without sound (user32.rs, miles.rs), so the user can go on working meanwhile.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock, mpsc};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use crate::platform::input::Scroll;
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{Fullscreen, Window, WindowId};
use objc2::rc::Retained;
use objc2::ClassType;
use objc2::msg_send;
use objc2::runtime::AnyObject;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use objc2_app_kit::{NSBitmapImageRep, NSCursor, NSDeviceRGBColorSpace, NSImage};
use objc2_foundation::{NSPoint, NSSize};

/// The game thread's own stack (the recompiled functions' frames; the game's stack is in
/// guest memory). Only what's touched takes memory.
const GAME_STACK: usize = 64 << 20;

/// What the game thread asks of the main thread.
pub enum Request {
    /// A window with a title bar (`window_title`) and this inner size; answers whether it worked.
    Create { width: u32, height: u32, reply: mpsc::Sender<bool> },
    Show,
    CursorVisible(bool),
    /// The cursor picture the game draws now (cursor.rs, hardware cursor); None: no cursor.
    Cursor(Option<crate::platform::mac::cursor::Picture>),
    /// The shown frame's width changed (display.rs's presenter): the cursor's scale follows.
    FrameWidthChanged,
    /// Enter or leave full screen, as Ctrl+Cmd+F (an input script's `fullscreen`).
    ToggleFullscreen,
    Destroy,
}

/// What happened to the window, for the game thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// The close button.
    Close,
    /// The game became active (its window is visible: true) or stopped being (false).
    Focus(bool),
    /// The mouse moved to this point of the game's picture (640x480, wider in widescreen; whatever the window's size).
    MouseMove(u32, u32),
    /// A mouse button (0 left, 1 right, 2 middle) went down (true) or up.
    MouseButton(u8, bool),
    /// A key went down (or repeats while held) or up; `text` is the character it types, if any.
    Key { code: winit::keyboard::KeyCode, pressed: bool, repeat: bool, text: Option<char> },
    /// Two fingers moved on the trackpad, or the mouse wheel turned (scroll_pan.rs).
    Scroll(Scroll),
}

/// A point in the window (in pixels, `width` x `height`) as a point of the game's picture,
/// which sits where `display::fit` puts it. Points on the black bars or outside the window are
/// clamped to the picture's nearest edge.
pub fn to_picture(x: f64, y: f64, width: u32, height: u32) -> (u32, u32) {
    to_picture_of(crate::platform::mac::display::shown_width(), x, y, width, height)
}

/// The same for a picture `picture` game pixels wide (widescreen: wider in full screen).
fn to_picture_of(picture: u32, x: f64, y: f64, width: u32, height: u32) -> (u32, u32) {
    let (fx, fy, fw, fh) = crate::platform::mac::display::fit_picture(picture, width, height);
    let scale = |v: f64, start: u32, size: u32, picture: usize| -> u32 {
        (((v - start as f64) * picture as f64 / size as f64).floor().max(0.0) as u32).min(picture as u32 - 1)
    };
    (scale(x, fx, fw, picture as usize), scale(y, fy, fh, crate::platform::mac::display::HEIGHT))
}

/// The widest shape among the Mac's displays, as a widescreen width (widescreen.rs,
/// `width_for`): 854 for 16:9, 768 for 16:10, 640 for none. Main thread, before the game starts.
/// On a display with a camera notch, full screen gets only the area below it (the frame less
/// `safeAreaInsets`, macOS 12+), which is wider in shape (1512 × 949 points: 764, not 738 for the
/// whole 1512 × 982); both shapes count, so the surfaces fit whichever the window gets.
pub fn widest_display() -> u32 {
    let mut widest = crate::game::widescreen::NARROW;
    // SAFETY: NSScreen's class methods on the main thread; `frame` is an NSRect in points.
    unsafe {
        let Some(class) = objc2::runtime::AnyClass::get("NSScreen") else { return widest };
        let screens: *mut AnyObject = msg_send![class, screens];
        if screens.is_null() {
            return widest;
        }
        let count: usize = msg_send![screens, count];
        for i in 0..count {
            let screen: *mut AnyObject = msg_send![screens, objectAtIndex: i];
            let frame: objc2_foundation::NSRect = msg_send![screen, frame];
            let w = crate::game::widescreen::width_for(frame.size.width as u32, frame.size.height as u32);
            widest = widest.max(w);
            let safe_area = objc2::sel!(safeAreaInsets);
            let answers: bool = msg_send![screen, respondsToSelector: safe_area];
            if answers {
                let insets: objc2_foundation::NSEdgeInsets = msg_send![screen, safeAreaInsets];
                let (width, height) = (frame.size.width - insets.left - insets.right, frame.size.height - insets.top - insets.bottom);
                if width > 0.0 && height > 0.0 {
                    widest = widest.max(crate::game::widescreen::width_for(width as u32, height as u32));
                }
            }
        }
    }
    widest
}

/// `--fullscreen`: start in full screen (set before the window opens).
pub static START_FULLSCREEN: AtomicBool = AtomicBool::new(false);
/// `--windowed`: start in a window even if the last run ended in full screen.
pub static START_WINDOWED: AtomicBool = AtomicBool::new(false);
/// `--background`: never focus or show the window (set before the event loop starts).
pub static BACKGROUND: AtomicBool = AtomicBool::new(false);

/// Whether the program runs in the background (`--background`).
pub fn background() -> bool {
    BACKGROUND.load(Ordering::Relaxed)
}

/// The remembered window width in points (registry.rs, our `width` setting), if it is sensible.
fn saved_width() -> Option<u32> {
    crate::platform::registry::port_setting("width").filter(|w| (320..=10000).contains(w))
}

/// Whether the last run was in full screen when it ended (our `fullscreen` setting: 1 or 0).
fn saved_fullscreen() -> bool {
    crate::platform::registry::port_setting("fullscreen") == Some(1)
}

/// The remembered window position in points (our `x` and `y` settings, whole numbers that may be
/// negative on a screen left of or above the main one).
fn saved_position() -> Option<(i32, i32)> {
    let (x, y) = (crate::platform::registry::port_setting("x")?, crate::platform::registry::port_setting("y")?);
    Some((x as i32, y as i32))
}

static PROXY: OnceLock<EventLoopProxy<Request>> = OnceLock::new();
/// Events not yet read by the game thread. Locked only for a moment on either side.
static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
/// The mouse's last point as a point of a 640 frame shown in the window (`mouse_in_narrow`).
static NARROW_MOUSE: Mutex<Option<(u32, u32)>> = Mutex::new(None);

/// The mouse's last point in the window as a point of a 640 frame (the original's look),
/// whatever the width of the frame shown: where the original's picture, which fades over a wide
/// frame in its middle 640 at the same scale, has the cursor (render/original_look.rs). None
/// before the mouse moved over the window (and in background runs).
pub fn mouse_in_narrow() -> Option<(u32, u32)> {
    *NARROW_MOUSE.lock().unwrap()
}
/// Signalled whenever an event joins EVENTS (`wait_events`).
static EVENT_POSTED: Condvar = Condvar::new();
static FOCUSED: AtomicBool = AtomicBool::new(false);
/// The window is hidden, minimised or covered (winit's `Occluded`).
static OCCLUDED: AtomicBool = AtomicBool::new(false);
/// The setting `background-sound` (main.rs): the game plays on, heard, while another app is the
/// active one, also with its window hidden.
pub static BACKGROUND_SOUND: AtomicBool = AtomicBool::new(false);
/// What the game was last told: active (true) or not. It is active while the window is visible,
/// focused or not, and with `background-sound` always (`sync_active`).
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Whether the game runs: its window is visible (focused or not). Hidden, minimised or covered:
/// it pauses, as on Windows when the window is not the active one, unless `background-sound` is on.
pub fn game_active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// The game runs but its window is not the active one, or is hidden (`background-sound`): it
/// draws only 10 frames a second (vsync.rs). Never in `--background` runs, which are hidden by
/// design.
pub fn in_background() -> bool {
    !background() && ACTIVE.load(Ordering::Relaxed) && (!FOCUSED.load(Ordering::Relaxed) || OCCLUDED.load(Ordering::Relaxed))
}

/// Whether the sound should be silent (audio.rs fades it out): the window is not the active one,
/// or not visible, and `background-sound` is off.
pub fn quiet() -> bool {
    !background() && !FOCUSED.load(Ordering::Relaxed) && !BACKGROUND_SOUND.load(Ordering::Relaxed)
}

/// Sends a request to the main thread.
pub fn request(r: Request) {
    if PROXY.get().expect("window event loop not started").send_event(r).is_err() {
        eprintln!("gorky17: warning: the window's event loop has ended");
    }
}

/// The events since the last call, oldest first.
pub fn take_events() -> Vec<Event> {
    std::mem::take(&mut *EVENTS.lock().unwrap())
}

/// Sleeps until an event is waiting (at once if one already is); `take_events` then reads it.
pub fn wait_events() {
    let mut events = EVENTS.lock().unwrap();
    while events.is_empty() {
        events = EVENT_POSTED.wait(events).unwrap();
    }
}

/// Whether the window is the active one.
pub fn focused() -> bool {
    FOCUSED.load(Ordering::Relaxed)
}

/// The game's name on the Mac: the Dock, the menu bar and the app switcher.
const APP_NAME: &str = "Gorky 17";

/// The window's title, whatever title the game asks for (it differs between releases).
fn window_title() -> String {
    format!("Gorky 17 Redacted Unofficial v{}", settings::VERSION)
}

/// Starts the event loop on this (the main) thread and `game` on the game thread. The game
/// ends the program (`std::process::exit`); so does closing the event loop.
pub fn run(game: impl FnOnce() + Send + 'static) -> ! {
    // The program is the file Game: name it for macOS (settings::app_name).
    settings::app_name::set_process_name(APP_NAME);
    let mut builder = EventLoop::<Request>::with_user_event();
    if background() {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        // Never made the active app, no Dock icon, no menu bar of its own.
        builder.with_activation_policy(ActivationPolicy::Prohibited).with_activate_ignoring_other_apps(false);
    }
    let event_loop = match builder.build() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("gorky17: cannot start the window system: {e}");
            std::process::exit(3);
        }
    };
    if !settings::app_name::set_display_name(APP_NAME) {
        eprintln!("gorky17: warning: macOS took no display name: the Dock shows the file's name");
    }
    PROXY.set(event_loop.create_proxy()).ok();
    // A panic on any thread ends the program (exit code 101, as Rust's own): otherwise a panic
    // on the game thread leaves the window's event loop running with nothing behind it, and an
    // unattended run hangs. Its crash report first (crash_report.rs).
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        super::crash_report::panic(info);
        std::process::exit(101);
    }));
    std::thread::Builder::new()
        .name("game".into())
        .stack_size(GAME_STACK)
        .spawn(move || {
            crate::testing::light_picture::lower_priority();
            game();
            std::process::exit(0);
        })
        .expect("cannot start the game thread");
    crate::testing::light_picture::lower_priority();
    let mut app = App { window: None, display: None, modifiers: ModifiersState::empty(), cursor: None, ns_cursor: None, saved_width: None, saved_position: None, saved_fullscreen: None, mouse: None };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("gorky17: the window's event loop failed: {e}");
    }
    std::process::exit(0)
}

struct App {
    window: Option<Window>,
    /// Metal, once the window exists (display.rs).
    display: Option<crate::platform::mac::display::Display>,
    /// The modifier keys held now (for Ctrl+Cmd+F).
    modifiers: ModifiersState,
    /// The hardware cursor's picture (cursor.rs) and the Mac cursor made from it for the
    /// window's present size; an empty one while the game draws no cursor.
    cursor: Option<crate::platform::mac::cursor::Picture>,
    ns_cursor: Option<Retained<NSCursor>>,
    /// The windowed width last written to the registry (points).
    saved_width: Option<u32>,
    /// The same for the window's top-left corner.
    saved_position: Option<(i32, i32)>,
    /// The full-screen state last written to the registry.
    saved_fullscreen: Option<bool>,
    /// The mouse's last point in the window (pixels), to give the game again when the frame's
    /// width changes (`mouse_moved`).
    mouse: Option<(f64, f64)>,
}

impl App {
    /// The mouse at the window's point `(x, y)` (pixels): its point of the picture to the game.
    fn mouse_moved(&self, x: f64, y: f64) {
        let Some(w) = &self.window else { return };
        let size = w.inner_size();
        // Within the trap's margin (trap.rs, INSET) of an edge counts as the edge.
        let snap = (crate::platform::mac::trap::INSET + 1.0) * w.scale_factor();
        let edge = |v: f64, len: u32| if !crate::platform::mac::trap::holding() { v } else if v <= snap { 0.0 } else if v >= len as f64 - snap { len as f64 } else { v };
        let (x, y) = (edge(x, size.width), edge(y, size.height));
        *NARROW_MOUSE.lock().unwrap() = Some(to_picture_of(crate::game::widescreen::NARROW, x, y, size.width, size.height));
        let (x, y) = to_picture(x, y, size.width, size.height);
        self.post(Event::MouseMove(x, y));
    }

    /// Makes the Mac cursor for the picture at the window's present scale: as many screen
    /// pixels per game pixel as the picture has (display.rs, `fit`), sized in points so a
    /// Retina screen shows it at full resolution; the hotspot at the mouse point.
    fn make_cursor(&mut self) {
        let Some(w) = &self.window else { return };
        if !crate::platform::mac::cursor::hardware() {
            return;
        }
        let size = w.inner_size();
        let pixels_per_point = w.scale_factor();
        let scale = crate::platform::mac::display::fit(size.width, size.height).3 as f64 / crate::platform::mac::display::HEIGHT as f64;
        let empty = crate::platform::mac::cursor::Picture { width: 1, height: 1, hot_x: 0, hot_y: 0, pixels: vec![None] };
        let picture = self.cursor.as_ref().unwrap_or(&empty);
        let upscaled = if crate::state().upscale_cursor { crate::platform::mac::cursor::upscaled(picture, scale) } else { None };
        let (pw, ph, rgba) = upscaled.unwrap_or_else(|| crate::platform::mac::cursor::scale(picture, scale));
        self.ns_cursor = Some(mac_cursor(pw, ph, &rgba, pixels_per_point, picture.hot_x as f64 * scale, picture.hot_y as f64 * scale));
        self.set_cursor();
    }

    /// Shows our cursor (winit's cursor rect would show its hidden one when the mouse enters).
    fn set_cursor(&self) {
        if let Some(c) = &self.ns_cursor {
            unsafe { c.set() };
        }
    }

    /// Tells the cursor trap (trap.rs) where the window's content area is, in screen points.
    fn publish_bounds(&self) {
        if let Some(w) = &self.window {
            crate::platform::mac::trap::set_refresh(w.current_monitor().and_then(|m| m.refresh_rate_millihertz()));
            if let Ok(p) = w.inner_position() {
                let (size, scale) = (w.inner_size(), w.scale_factor());
                crate::platform::mac::trap::set_bounds(p.x as f64 / scale, p.y as f64 / scale, size.width as f64 / scale, size.height as f64 / scale);
            }
        }
    }

    fn post(&self, e: Event) {
        EVENTS.lock().unwrap().push(e);
        EVENT_POSTED.notify_one();
    }

    /// Tells the game when the window becomes visible or hidden (not when it only gains or loses
    /// focus). With `background-sound` a hidden window counts as visible, so the game plays on:
    /// paused, it would start no sound and change no track.
    fn sync_active(&self) {
        let active = !OCCLUDED.load(Ordering::Relaxed) || BACKGROUND_SOUND.load(Ordering::Relaxed);
        if ACTIVE.swap(active, Ordering::Relaxed) != active {
            self.post(Event::Focus(active));
        }
    }

    /// Keeps the window at the picture's 4:3 while it is dragged (the Mac's own aspect-ratio
    /// lock on the content area), so a windowed game never has bars. `full` lifts the lock for
    /// full screen (the picture then sits centred, black around it, display.rs `fit`).
    fn set_aspect(&self, full: bool) {
        let Some(w) = &self.window else { return };
        let Ok(handle) = w.window_handle() else { return };
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else { return };
        let view = appkit.ns_view.as_ptr() as *mut AnyObject;
        // SAFETY: the view is the window's live NSView, on the main thread. Setting the content
        // resize increments to 1×1 is how AppKit lifts an aspect ratio (the two exclude each other).
        unsafe {
            let window: *mut AnyObject = msg_send![view, window];
            if window.is_null() {
                return;
            }
            if full {
                let _: () = msg_send![window, setContentResizeIncrements: NSSize::new(1.0, 1.0)];
            } else {
                let _: () = msg_send![window, setContentAspectRatio: NSSize::new(crate::platform::mac::display::WIDTH as f64, crate::platform::mac::display::HEIGHT as f64)];
            }
        }
    }

    /// Sets the lock for the window's present state (windowed: on).
    fn update_aspect(&self) {
        if let Some(w) = &self.window {
            self.set_aspect(w.fullscreen().is_some());
        }
    }

    /// Writes the windowed width and position to `Saves/Registry.ini` (section `[Window]`) when
    /// they changed, so the next start opens the same way. Not in full screen (that is the
    /// screen's own size and place) and not in background runs.
    fn remember_geometry(&mut self) {
        let Some(w) = &self.window else { return };
        if background() || w.fullscreen().is_some() || !w.is_visible().unwrap_or(false) {
            return;
        }
        let scale = w.scale_factor();
        let width = (w.inner_size().width as f64 / scale).round() as u32;
        let position = w.outer_position().ok().map(|p| ((p.x as f64 / scale).round() as i32, (p.y as f64 / scale).round() as i32));
        let position = position.or(self.saved_position);
        if Some(width) == self.saved_width && position == self.saved_position {
            return;
        }
        let mut settings = vec![("width", width)];
        if let Some((x, y)) = position {
            settings.extend([("x", x as u32), ("y", y as u32)]);
        }
        crate::platform::registry::set_port_settings(&settings);
        (self.saved_width, self.saved_position) = (Some(width), position);
    }

    /// Writes whether the window is in full screen (our `fullscreen` setting) when that changed,
    /// so the next start opens the same way. Only while the window is shown (it opens in a window
    /// and goes full screen just after), and not in background runs.
    fn remember_fullscreen(&mut self) {
        let Some(w) = &self.window else { return };
        if background() || !w.is_visible().unwrap_or(false) {
            return;
        }
        let full = w.fullscreen().is_some();
        if self.saved_fullscreen != Some(full) {
            crate::platform::registry::set_port_settings(&[("fullscreen", full as u32)]);
            self.saved_fullscreen = Some(full);
        }
    }

    fn toggle_fullscreen(&self) {
        if let Some(w) = &self.window {
            // Entering: lift the lock first (AppKit would fit the full-screen window to it);
            // leaving: the Resized event puts it back.
            if w.fullscreen().is_none() {
                self.set_aspect(true);
            }
            // Borderless on the window's own display: on macOS a full-screen space of its own.
            w.set_fullscreen(if w.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) });
        }
    }
}

impl ApplicationHandler<Request> for App {
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, request: Request) {
        match request {
            Request::Create { width, height, reply } => {
                // Hidden until the game shows it (ShowWindow). Resizable, at least half size. The
                // size the user last chose (Registry.ini) wins over the game's 640×480; the lock
                // keeps it 4:3. Not in background runs (they never show it, and tests stay the same).
                let remembered = if background() { None } else { saved_width() };
                self.saved_width = remembered;
                let (width, height) = remembered.map_or((width, height), |w| (w, w * 3 / 4));
                let min = LogicalSize::new(320, 240);
                // The position too, if its title bar is still on a screen (a monitor may be gone).
                let position = if background() { None } else { saved_position() }.filter(|&(x, y)| {
                    event_loop.available_monitors().any(|m| {
                        let s = m.scale_factor();
                        let (mx, my, mw, mh) = (m.position().x as f64 / s, m.position().y as f64 / s, m.size().width as f64 / s, m.size().height as f64 / s);
                        let (x, y) = (x as f64 + 100.0, y as f64 + 10.0);
                        x >= mx && x < mx + mw && y >= my && y < my + mh
                    })
                });
                self.saved_position = position;
                let mut attributes = Window::default_attributes()
                    .with_title(window_title())
                    .with_inner_size(LogicalSize::new(width, height))
                    .with_min_inner_size(min)
                    .with_resizable(true)
                    .with_visible(false);
                if let Some((x, y)) = position {
                    attributes = attributes.with_position(LogicalPosition::new(x as f64, y as f64));
                }
                let ok = match event_loop.create_window(attributes) {
                    Ok(w) => {
                        if crate::platform::mac::cursor::hardware() {
                            w.set_cursor_visible(false);
                        }
                        self.display = crate::platform::mac::display::Display::new(&w);
                        self.window = Some(w);
                        self.update_aspect();
                        self.publish_bounds();
                        true
                    }
                    Err(e) => {
                        eprintln!("gorky17: cannot create the window: {e}");
                        false
                    }
                };
                reply.send(ok).ok();
            }
            // In the background the window stays hidden (frames are drawn for nobody).
            Request::Show if background() => {}
            Request::Show => {
                if let Some(w) = &self.window {
                    w.set_visible(true);
                    w.focus_window();
                    // The display link once the view is on screen (vsync.rs).
                    if let Some(d) = self.display.as_mut() {
                        d.start_refreshes(w);
                    }
                    // Full screen if asked (--fullscreen) or if the last run ended in it.
                    let remembered = !START_WINDOWED.load(Ordering::Relaxed) && saved_fullscreen();
                    self.saved_fullscreen = Some(remembered);
                    if START_FULLSCREEN.swap(false, Ordering::Relaxed) || remembered {
                        self.set_aspect(true);
                        w.set_fullscreen(Some(Fullscreen::Borderless(None)));
                    }
                }
            }
            // With the hardware cursor winit's stays hidden (ours is set over it).
            Request::CursorVisible(_) if crate::platform::mac::cursor::hardware() => {}
            Request::CursorVisible(visible) => {
                if let Some(w) = &self.window {
                    w.set_cursor_visible(visible);
                }
            }
            Request::Cursor(picture) => {
                self.cursor = picture;
                self.make_cursor();
            }
            Request::FrameWidthChanged => {
                self.make_cursor();
                // The picture sits elsewhere in the window now (F1's switch of the look, a
                // location in widescreen): the mouse, which has not moved, is at another point
                // of it. Left at the game's old point until the mouse moved, the game's cursor
                // showed off by the frames' difference.
                if let Some((x, y)) = self.mouse {
                    self.mouse_moved(x, y);
                }
            }
            Request::ToggleFullscreen => self.toggle_fullscreen(),
            Request::Destroy => {
                self.display = None;
                self.window = None;
            }
        }
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            // Closing is the game's decision: user32.rs sets its quit flag; the window stays until it ends.
            WindowEvent::CloseRequested => self.post(Event::Close),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let (Some(d), Some(w)) = (&self.display, &self.window) {
                    // Widescreen in full screen only: frames take the screen's shape (widescreen.rs).
                    let size = w.inner_size();
                    if crate::testing::pacing::enabled() {
                        eprintln!("pacing: window {}x{} pixels, full screen {}", size.width, size.height, w.fullscreen().is_some());
                    }
                    crate::game::widescreen::set_wanted(w.fullscreen().is_some(), size.width, size.height);
                    d.resize(w);
                }
                self.update_aspect();
                self.remember_geometry();
                self.remember_fullscreen();
                self.make_cursor();
                self.publish_bounds();
            }
            WindowEvent::Moved(_) => {
                self.remember_geometry();
                self.publish_bounds();
            }
            WindowEvent::Focused(f) => {
                FOCUSED.store(f, Ordering::Relaxed);
                self.publish_bounds();
                self.sync_active();
                self.set_cursor();
            }
            WindowEvent::Occluded(o) => {
                if OCCLUDED.swap(o, Ordering::Relaxed) != o && !background() {
                    let game = if !o { "the game goes on" } else if BACKGROUND_SOUND.load(Ordering::Relaxed) { "the game plays on, with its sound" } else { "the game pauses" };
                    eprintln!("gorky17: window {}: {game}", if o { "hidden" } else { "visible" });
                }
                self.sync_active();
            }
            WindowEvent::CursorEntered { .. } => self.set_cursor(),
            WindowEvent::CursorMoved { position, .. } => {
                let started = std::time::Instant::now();
                self.set_cursor();
                self.mouse = Some((position.x, position.y));
                self.mouse_moved(position.x, position.y);
                crate::testing::pacing::mouse_move(started.elapsed());
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scroll = match delta {
                    // The trackpad, in the window's pixels: in the game's, the picture's scale.
                    MouseScrollDelta::PixelDelta(p) => {
                        let Some(w) = &self.window else { return };
                        let size = w.inner_size();
                        let (.., h) = crate::platform::mac::display::fit(size.width, size.height);
                        let per_pixel = crate::platform::mac::display::HEIGHT as f64 / h.max(1) as f64;
                        Scroll { pixels: ((p.x * per_pixel) as f32, (p.y * per_pixel) as f32), lines: (0.0, 0.0) }
                    }
                    MouseScrollDelta::LineDelta(x, y) => Scroll { pixels: (0.0, 0.0), lines: (x, y) },
                };
                self.post(Event::Scroll(scroll));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    _ => return,
                };
                self.post(Event::MouseButton(b, state == ElementState::Pressed));
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    // Ctrl+Cmd+F is ours (full screen); Windows had no Cmd key, so the game
                    // never needs it.
                    if code == KeyCode::KeyF && self.modifiers.super_key() && self.modifiers.control_key() {
                        if event.state == ElementState::Pressed && !event.repeat {
                            self.toggle_fullscreen();
                        }
                        return;
                    }
                    // Cmd+M is ours too (music off and on, audio.rs): the window has no Minimize
                    // menu item to take it (winit's menu has none).
                    if code == KeyCode::KeyM
                        && crate::platform::mac::audio::MUSIC_TOGGLE.load(std::sync::atomic::Ordering::Relaxed)
                        && self.modifiers.super_key()
                        && !self.modifiers.control_key()
                        && !self.modifiers.alt_key()
                    {
                        if event.state == ElementState::Pressed && !event.repeat {
                            let off = crate::platform::mac::audio::toggle_music();
                            eprintln!("gorky17: music {}", if off { "off" } else { "on" });
                        }
                        return;
                    }
                    if crate::game::menus::quick_save::key(code, event.state == ElementState::Pressed, event.repeat, self.modifiers.super_key()) {
                        return;
                    }
                    if crate::game::menus::comparison_shots::key(code, event.state == ElementState::Pressed, event.repeat) {
                        return;
                    }
                    let text = event.text.as_ref().and_then(|t| {
                        let mut chars = t.chars();
                        match (chars.next(), chars.next()) {
                            (Some(c), None) => Some(c),
                            _ => None,
                        }
                    });
                    self.post(Event::Key { code, pressed: event.state == ElementState::Pressed, repeat: event.repeat, text });
                }
            }
            _ => {}
        }
    }
}

/// An NSCursor from premultiplied RGBA pixels (`width` x `height` screen pixels), sized in
/// points (`pixels_per_point`: 2 on Retina), its hotspot at (hot_x, hot_y) pixels from the top
/// left. Like winit's own (`cursor_from_image`), but winit sizes the image in pixels as points,
/// which a Retina screen shows twice as large, and blurred.
fn mac_cursor(width: usize, height: usize, rgba: &[u8], pixels_per_point: f64, hot_x: f64, hot_y: f64) -> Retained<NSCursor> {
    unsafe {
        let bitmap = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            width as isize,
            height as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            width as isize * 4,
            32,
        )
        .expect("cursor bitmap");
        std::slice::from_raw_parts_mut(bitmap.bitmapData(), rgba.len()).copy_from_slice(rgba);
        let points = NSSize::new(width as f64 / pixels_per_point, height as f64 / pixels_per_point);
        bitmap.setSize(points);
        let image = NSImage::initWithSize(NSImage::alloc(), points);
        image.addRepresentation(&bitmap);
        NSCursor::initWithImage_hotSpot(NSCursor::alloc(), &image, NSPoint::new(hot_x / pixels_per_point, hot_y / pixels_per_point))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_cursor_is_sized_in_points() {
        // The 32x26 pointer at 3.75 screen pixels per game pixel (full screen on a 2880x1800
        // Retina display): 120x98 pixels, 60x49 points, hotspot (22, 22) game pixels of a
        // crosshair at 3.75 = 82.5 pixels = 41.25 points.
        let rgba = vec![255u8; 120 * 98 * 4];
        let c = mac_cursor(120, 98, &rgba, 2.0, 82.5, 82.5);
        let (size, hot) = unsafe { (c.image().size(), c.hotSpot()) };
        assert_eq!((size.width, size.height, hot.x, hot.y), (60.0, 49.0, 41.25, 41.25));
    }

    #[test]
    fn window_points_to_picture_points() {
        // A 4:3 window is all picture: a 1280x960 Retina window is the 640x480 screen twice.
        assert_eq!(to_picture(0.0, 0.0, 1280, 960), (0, 0));
        assert_eq!(to_picture(640.0, 600.0, 1280, 960), (320, 300));
        assert_eq!(to_picture(1279.9, 959.9, 1280, 960), (639, 479));
        // Outside the window (dragging past its edge): clamped to the screen.
        assert_eq!(to_picture(-5.0, 2000.0, 1280, 960), (0, 479));
        // Full screen on a 2880x1800 display: the picture is 2400x1800 at x 240 (3.75x).
        assert_eq!(to_picture(240.0, 0.0, 2880, 1800), (0, 0));
        assert_eq!(to_picture(1440.0, 900.0, 2880, 1800), (320, 240));
        assert_eq!(to_picture(2639.0, 1799.0, 2880, 1800), (639, 479));
        // On the black bars: the nearest edge.
        assert_eq!(to_picture(100.0, 900.0, 2880, 1800), (0, 240));
        assert_eq!(to_picture(2800.0, 900.0, 2880, 1800), (639, 240));
    }

    #[test]
    fn window_points_to_wide_picture_points() {
        // Full screen on a 2880x1800 display with a 768-wide frame (16:10): the whole screen.
        assert_eq!(to_picture_of(768, 0.0, 0.0, 2880, 1800), (0, 0));
        assert_eq!(to_picture_of(768, 1440.0, 900.0, 2880, 1800), (384, 240));
        assert_eq!(to_picture_of(768, 2879.0, 1799.0, 2880, 1800), (767, 479));
        // 854 wide on a 3456x2234 display (a little narrower than 16:9): bars above and below.
        let (x, y, w, h) = crate::platform::mac::display::fit_picture(854, 3456, 2234);
        assert_eq!((x, w), (0, 3456));
        assert!(y > 0 && h < 2234);
        assert_eq!(to_picture_of(854, 3455.0, 1117.0, 3456, 2234).0, 853);
    }
}
