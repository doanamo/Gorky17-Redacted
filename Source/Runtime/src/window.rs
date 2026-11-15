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
//! The window can be resized; the picture keeps its 640×480 pixels and 4:3 shape inside it
//! (display.rs, `fit`). **Full screen:** the window's green button, Ctrl+Cmd+F (the Mac's usual
//! keys, handled here and not passed to the game), or `--fullscreen` at start.
//!
//! **`--background`** (for repros and tests): the program never takes focus or shows its
//! window (no Dock icon either); the game runs as if its window were active, without the Mac's
//! input and without sound (user32.rs, miles.rs), so the user can go on working meanwhile.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{Fullscreen, Window, WindowId};

/// The game thread's own stack (the recompiled functions' frames; the game's stack is in
/// guest memory). Only what's touched takes memory.
const GAME_STACK: usize = 64 << 20;

/// What the game thread asks of the main thread.
pub enum Request {
    /// A window with a title bar and this inner size; answers whether it worked.
    Create { title: String, width: u32, height: u32, reply: mpsc::Sender<bool> },
    Show,
    CursorVisible(bool),
    /// Show the newest frame (display.rs).
    Present,
    Destroy,
}

/// What happened to the window, for the game thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// The close button.
    Close,
    /// The window became the active one (true) or stopped being it (false).
    Focus(bool),
    /// The mouse moved to this point of the game's picture (640x480, whatever the window's size).
    MouseMove(u32, u32),
    /// A mouse button (0 left, 1 right, 2 middle) went down (true) or up.
    MouseButton(u8, bool),
    /// A key went down (or repeats while held) or up; `text` is the character it types, if any.
    Key { code: winit::keyboard::KeyCode, pressed: bool, repeat: bool, text: Option<char> },
}

/// A point in the window (in pixels, `width` x `height`) as a point of the game's picture,
/// which sits where `display::fit` puts it. Points on the black bars or outside the window are
/// clamped to the picture's nearest edge.
pub fn to_picture(x: f64, y: f64, width: u32, height: u32) -> (u32, u32) {
    let (fx, fy, fw, fh) = crate::display::fit(width, height);
    let scale = |v: f64, start: u32, size: u32, picture: usize| -> u32 {
        (((v - start as f64) * picture as f64 / size as f64).floor().max(0.0) as u32).min(picture as u32 - 1)
    };
    (scale(x, fx, fw, crate::display::WIDTH), scale(y, fy, fh, crate::display::HEIGHT))
}

/// `--fullscreen`: start in full screen (set before the window opens).
pub static START_FULLSCREEN: AtomicBool = AtomicBool::new(false);
/// `--background`: never focus or show the window (set before the event loop starts).
pub static BACKGROUND: AtomicBool = AtomicBool::new(false);

/// Whether the program runs in the background (`--background`).
pub fn background() -> bool {
    BACKGROUND.load(Ordering::Relaxed)
}

static PROXY: OnceLock<EventLoopProxy<Request>> = OnceLock::new();
/// Events not yet read by the game thread. Locked only for a moment on either side.
static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
static FOCUSED: AtomicBool = AtomicBool::new(false);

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

/// Whether the window is the active one.
pub fn focused() -> bool {
    FOCUSED.load(Ordering::Relaxed)
}

/// Starts the event loop on this (the main) thread and `game` on the game thread. The game
/// ends the program (`std::process::exit`); so does closing the event loop.
pub fn run(game: impl FnOnce() + Send + 'static) -> ! {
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
    PROXY.set(event_loop.create_proxy()).ok();
    // A panic on any thread ends the program (exit code 101, as Rust's own): otherwise a panic
    // on the game thread leaves the window's event loop running with nothing behind it, and an
    // unattended run hangs.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        std::process::exit(101);
    }));
    std::thread::Builder::new()
        .name("game".into())
        .stack_size(GAME_STACK)
        .spawn(move || {
            game();
            std::process::exit(0);
        })
        .expect("cannot start the game thread");
    let mut app = App { window: None, display: None, modifiers: ModifiersState::empty() };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("gorky17: the window's event loop failed: {e}");
    }
    std::process::exit(0)
}

struct App {
    window: Option<Window>,
    /// Metal, once the window exists (display.rs).
    display: Option<crate::display::Display>,
    /// The modifier keys held now (for Ctrl+Cmd+F).
    modifiers: ModifiersState,
}

impl App {
    fn post(&self, e: Event) {
        EVENTS.lock().unwrap().push(e);
    }

    fn toggle_fullscreen(&self) {
        if let Some(w) = &self.window {
            // Borderless on the window's own display: on macOS a full-screen space of its own.
            w.set_fullscreen(if w.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) });
        }
    }
}

impl ApplicationHandler<Request> for App {
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, request: Request) {
        match request {
            Request::Create { title, width, height, reply } => {
                // Hidden until the game shows it (ShowWindow). Resizable, at least half size.
                let attributes = Window::default_attributes()
                    .with_title(title)
                    .with_inner_size(LogicalSize::new(width, height))
                    .with_min_inner_size(LogicalSize::new(width / 2, height / 2))
                    .with_resizable(true)
                    .with_visible(false);
                let ok = match event_loop.create_window(attributes) {
                    Ok(w) => {
                        self.display = crate::display::Display::new(&w);
                        self.window = Some(w);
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
                    if START_FULLSCREEN.swap(false, Ordering::Relaxed) {
                        w.set_fullscreen(Some(Fullscreen::Borderless(None)));
                    }
                }
            }
            Request::CursorVisible(visible) => {
                if let Some(w) = &self.window {
                    w.set_cursor_visible(visible);
                }
            }
            Request::Present => {
                if let Some(d) = &self.display {
                    d.present();
                }
            }
            Request::Destroy => {
                self.display = None;
                self.window = None;
            }
        }
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            // Closing is the game's decision (it gets WM_CLOSE); the window stays until then.
            WindowEvent::CloseRequested => self.post(Event::Close),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let (Some(d), Some(w)) = (&self.display, &self.window) {
                    d.resize(w);
                }
            }
            WindowEvent::Focused(f) => {
                FOCUSED.store(f, Ordering::Relaxed);
                self.post(Event::Focus(f));
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(w) = &self.window {
                    let size = w.inner_size();
                    let (x, y) = to_picture(position.x, position.y, size.width, size.height);
                    self.post(Event::MouseMove(x, y));
                }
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
