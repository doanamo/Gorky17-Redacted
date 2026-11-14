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

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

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
    let event_loop = match EventLoop::<Request>::with_user_event().build() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("gorky17: cannot start the window system: {e}");
            std::process::exit(3);
        }
    };
    PROXY.set(event_loop.create_proxy()).ok();
    std::thread::Builder::new()
        .name("game".into())
        .stack_size(GAME_STACK)
        .spawn(move || {
            game();
            std::process::exit(0);
        })
        .expect("cannot start the game thread");
    let mut app = App { window: None, display: None };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("gorky17: the window's event loop failed: {e}");
    }
    std::process::exit(0)
}

struct App {
    window: Option<Window>,
    /// Metal, once the window exists (display.rs).
    display: Option<crate::display::Display>,
}

impl App {
    fn post(&self, e: Event) {
        EVENTS.lock().unwrap().push(e);
    }
}

impl ApplicationHandler<Request> for App {
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, request: Request) {
        match request {
            Request::Create { title, width, height, reply } => {
                // Hidden until the game shows it (ShowWindow), not resizable for now.
                let attributes = Window::default_attributes()
                    .with_title(title)
                    .with_inner_size(LogicalSize::new(width, height))
                    .with_resizable(false)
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
            Request::Show => {
                if let Some(w) = &self.window {
                    w.set_visible(true);
                    w.focus_window();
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
            _ => {}
        }
    }
}
