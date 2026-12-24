//! USER32 (and GDI32's GetStockObject): window classes, the window, its messages and the
//! cursor, on the game thread. The Mac window itself is window.rs, on the main thread.
//!
//! What the game does (Runtime/Platform.md, "The window (winit)"): `f_00401020` registers
//! one window class whose window procedure is `f_00403da0`, and creates one window: normally a
//! borderless window the size of the screen (`GetSystemMetrics`), with the `debug` switch a
//! 640×480 window with a title bar. Its own loop (`f_00403d00`) takes messages with
//! `PeekMessageA` and hands them to the window procedure with `DispatchMessageA`.
//!
//! How it's done here:
//! - The screen is 640×480 (the display mode the game sets with DirectDraw), so the window is
//!   640×480. On the Mac it always has a title bar; the size the game asks for is the inside.
//! - Messages Windows *sends* (straight to the window procedure: WM_CREATE while creating,
//!   WM_SHOWWINDOW and WM_SIZE while showing) are sent the same way here. Messages it *posts*
//!   (from the user: closing, focus, mouse and keyboard, made by input.rs) go into the queue
//!   PeekMessageA reads.
//! - Deterministic mode (`--deterministic`) ignores focus changes and the Mac's input (they
//!   depend on the user), posts one activation when the window is first shown instead, and takes
//!   its input from a script (`--input`).
//!
//! Calling the window procedure means running game code from inside a Windows function, so
//! the rules of Recompiler Design section 15 apply: nothing that needs cleanup (Vec, String,
//! locks) is alive while it runs.

use bridge::windows::user32::*;
use bridge::windows::WinCall;
use bridge::windows::types::{Msg, Point, Rect, WndClassEx};
use crate::platform::mac::window::{self, Event, Request};
use std::collections::VecDeque;

/// The screen the game sees: the 640×480 display mode it switches to.
const SCREEN_WIDTH: u32 = 640;
const SCREEN_HEIGHT: u32 = 480;
/// Handles: windows, cursors, icons, GDI objects (each its own range, apart from files.rs').
const WINDOW_HANDLES: u32 = 0x0005_0000;
const CURSOR_HANDLES: u32 = 0x0006_0000;
const ICON_HANDLES: u32 = 0x0007_0000;
const GDI_OBJECTS: u32 = 0x0008_0000;
/// Class atoms (RegisterClassExA's result).
const FIRST_ATOM: u32 = 0xc000;


struct Class {
    name: String,
    window_proc: u32,
}

struct Win {
    window_proc: u32,
    width: u32,
    height: u32,
    style: u32,
    ex_style: u32,
    user_data: u32,
}

#[derive(Default)]
pub struct User32 {
    classes: Vec<Class>,
    windows: Vec<Option<Win>>,
    /// Posted messages: (window, message, wParam, lParam).
    queue: VecDeque<[u32; 4]>,
    /// ShowCursor's display count: the cursor shows while it's 0 or more.
    cursor_count: i32,
    /// The open dialog box (dialog.rs), if any.
    pub dialog: Option<crate::platform::dialog::Dialog>,
    /// Mouse and keyboard as Windows keeps them (input.rs).
    pub input: crate::platform::input::Input,
    /// Scripted input still to come (--input): actions by the frame they belong to.
    pub script: VecDeque<crate::platform::input::Step>,
    /// The script line and the video (its start) the last `video` step went to: a step from
    /// another line waits for another video (a down and an up from one line share it).
    pub script_video: Option<(usize, u64)>,
    /// How far the script's waits have got (testing/script_events.rs).
    pub script_waits: crate::testing::script_events::Waits,
}

impl User32 {
    /// No windows yet, and the input script to play (--input).
    pub fn with_script(script: Vec<crate::platform::input::Step>) -> User32 {
        User32 { script: script.into(), ..Default::default() }
    }

    fn window(&self, handle: u32) -> Option<&Win> {
        let i = handle.checked_sub(WINDOW_HANDLES)? / 4;
        self.windows.get(i as usize)?.as_ref()
    }

    fn window_mut(&mut self, handle: u32) -> Option<&mut Win> {
        let i = handle.checked_sub(WINDOW_HANDLES)? / 4;
        self.windows.get_mut(i as usize)?.as_mut()
    }

    /// The window that gets user events: the first one.
    fn main_window(&self) -> Option<u32> {
        self.windows.iter().position(|w| w.is_some()).map(|i| WINDOW_HANDLES + 4 * i as u32)
    }

    /// The window's close button. Windows would post WM_CLOSE, but once the game has started its
    /// main handler (`f_004011b0`) swallows it: the original had no close button (a borderless
    /// window). So the quit flag its window procedure would set for WM_CLOSE is set directly; the
    /// message pump (`f_00403d00`) sees it and ends the game the way the game's own exit does
    /// (`f_00401f20`, `exit_with_message`).
    fn request_close(&mut self) {
        bridge::program::QUIT.set(1);
    }

    /// The mouse now (picture pixels): the newest position given to the game's queue, the
    /// window's waiting events taken in first (ui_mouse.rs).
    pub fn mouse_now(&mut self) -> (u32, u32) {
        self.collect_events();
        self.input.mouse
    }

    /// Moves the window's events (main thread) into the message queue.
    fn collect_events(&mut self) {
        let Some(hwnd) = self.main_window() else { return };
        // Deterministic and background runs: no focus changes, no input from the user.
        let deterministic = crate::state().clock.is_deterministic() || window::background();
        for e in window::take_events() {
            match e {
                Event::Close => self.request_close(),
                Event::Focus(_) if deterministic => {}
                Event::Focus(active) => self.post_activation(hwnd, active),
                // Deterministic runs take their input from a script, never from the user.
                Event::MouseMove(..) | Event::MouseButton(..) | Event::Key { .. } | Event::Scroll(_) if deterministic => {}
                Event::Scroll(scroll) => self.input.scroll.add(scroll),
                Event::MouseMove(x, y) => {
                    let m = self.input.mouse_move(x, y);
                    self.post_input(hwnd, m);
                }
                Event::MouseButton(button, pressed) => {
                    let m = self.input.mouse_button(button, pressed, crate::state().clock.ticks());
                    self.post_input(hwnd, m);
                }
                Event::Key { code, pressed, text, .. } => {
                    if let Some(m) = self.input.key(code, pressed, text) {
                        self.post_input(hwnd, m);
                    }
                }
            }
        }
        self.apply_script(hwnd);
    }

    /// Posts the scripted actions whose frame has been flipped (--input).
    fn apply_script(&mut self, hwnd: u32) {
        use crate::platform::input::{Action, script_char};
        let frames = crate::state().ddraw.frames;
        while let Some(&crate::platform::input::Step { frame, in_video, line, action }) = self.script.front() {
            if let Action::Wait(event) = action {
                if !self.script_waits.over(event, frames) {
                    break;
                }
                self.script.pop_front();
                eprintln!("gorky17: input script: line {line}: {event:?} at frame {frames}");
                continue;
            }
            if frame > self.script_waits.script_frame(frames) {
                break;
            }
            if in_video {
                let Some(video) = crate::state().amstream.playing_since() else { break };
                if self.script_video.is_some_and(|(l, v)| v == video && l != line) {
                    break;
                }
                self.script_video = Some((line, video));
            }
            self.script.pop_front();
            self.script_waits.acted(frames);
            if crate::state().trace {
                eprintln!("  script at frame {frame}{}: {action:?}", if in_video { ", in a video" } else { "" });
            }
            let m = match action {
                Action::Move(x, y) => Some(self.input.mouse_move(x, y)),
                Action::Button(b, pressed) => Some(self.input.mouse_button(b, pressed, crate::state().clock.ticks())),
                Action::Key(code, pressed) if crate::game::menus::quick_save::key(code, pressed, false, false) => None,
                Action::Key(code, pressed) if crate::game::menus::comparison_shots::key(code, pressed, false) => None,
                Action::Key(code, pressed) => self.input.key(code, pressed, script_char(code)),
                Action::Char(ch, pressed) => {
                    self.input.key(crate::platform::input::char_key(ch), pressed, pressed.then_some(ch))
                }
                Action::Close => {
                    self.request_close();
                    None
                }
                Action::Width(w) => {
                    crate::game::widescreen::set_wanted_width(w);
                    None
                }
                Action::Fullscreen => {
                    crate::platform::mac::window::request(crate::platform::mac::window::Request::ToggleFullscreen);
                    None
                }
                // Natural scrolling: fingers moving down move the list down, toward its start.
                Action::Scroll(dx, dy) => {
                    self.input.scroll.add(crate::platform::input::Scroll { pixels: (dx as f32, dy as f32), lines: (0.0, 0.0) });
                    None
                }
                Action::Wait(_) => None, // taken above
            };
            if let Some(m) = m {
                self.post_input(hwnd, m);
            }
        }
    }

    /// Posts an input message (input.rs). Like Windows, a mouse move replaces one still
    /// waiting at the end of the queue: the game sees where the mouse is, not every step.
    pub fn post_input(&mut self, hwnd: u32, [message, wparam, lparam]: crate::platform::input::Message) {
        if message == WM_MOUSEMOVE {
            if let Some(last) = self.queue.back_mut() {
                if last[0] == hwnd && last[1] == message {
                    *last = [hwnd, message, wparam, lparam];
                    return;
                }
            }
        }
        if crate::state().trace {
            eprintln!("  input: message {message:#x}, {wparam:#x}, {lparam:#x}");
        }
        self.queue.push_back([hwnd, message, wparam, lparam]);
    }

    /// WM_ACTIVATEAPP and WM_ACTIVATE (WA_ACTIVE = 1, WA_INACTIVE = 0), as Windows sends them
    /// when the program becomes active or stops being it.
    fn post_activation(&mut self, hwnd: u32, active: bool) {
        self.queue.push_back([hwnd, WM_ACTIVATEAPP, active as u32, 0]);
        self.queue.push_back([hwnd, WM_ACTIVATE, active as u32, 0]);
    }
}

/// Calls a window procedure (stdcall: hwnd, message, wParam, lParam) and returns its result.
/// Section 15: the caller holds nothing that needs cleanup; neither does this function.
pub fn call_window_proc(c: &mut WinCall, window_proc: u32, hwnd: u32, message: u32, wparam: u32, lparam: u32) -> u32 {
    if crate::state().trace {
        eprintln!("  -> window procedure {window_proc:#x}(message {message:#x}, {wparam:#x}, {lparam:#x})");
    }
    c.callback(window_proc, &[hwnd, message, wparam, lparam])
}

/// A resource name: a number (MAKEINTRESOURCE) or a string.
fn resource_id(name: u32) -> u32 {
    if name < 0x1_0000 { name } else { 0xffff }
}

/// Runs the USER32 or GDI32 function `name`. False if it isn't one of these.
pub fn call(c: &mut WinCall, name: &str) -> bool {
    if name == "GDI32.DLL!GetStockObject" {
        let i = c.arg(0);
        c.ret(1, GDI_OBJECTS + i);
        return true;
    }
    let Some(function) = name.strip_prefix("USER32.DLL!") else { return false };
    if crate::platform::dialog::call(c, function) {
        return true;
    }
    let u = &mut crate::state().user32;
    match function {
        "LoadCursorA" => {
            // (instance, name): the system's cursors (IDC_ARROW = 0x7f00, ...); a handle that
            // names it. The game draws its own cursor in the picture.
            let id = resource_id(c.arg(1));
            c.ret(2, CURSOR_HANDLES + (id & 0xffff));
        }
        "LoadIconA" => {
            let id = resource_id(c.arg(1));
            c.ret(2, ICON_HANDLES + (id & 0xffff));
        }
        "RegisterClassExA" => {
            let Some(class) = c.arg_at::<WndClassEx>(0) else { c.fatal("RegisterClassExA without a class") };
            let (window_proc, class_name) = (class.window_proc().get(), class.class_name().get());
            let name = if class_name < 0x1_0000 { format!("#{class_name}") } else { String::from_utf8_lossy(&bridge::windows::read_str(class_name)).into_owned() };
            u.classes.push(Class { name, window_proc });
            c.ret(1, FIRST_ATOM + u.classes.len() as u32 - 1);
        }
        "GetSystemMetrics" => {
            let result = match c.arg(0) {
                0 => SCREEN_WIDTH,  // SM_CXSCREEN
                1 => SCREEN_HEIGHT, // SM_CYSCREEN
                n => {
                    eprintln!("gorky17: warning: GetSystemMetrics({n}) not known yet: 0");
                    0
                }
            };
            c.ret(1, result);
        }
        "AdjustWindowRect" => {
            // (rect, style, menu): the Mac adds its own title bar outside the size the game
            // asks for, so the rectangle stays as it is (CreateWindowExA takes it as the inside).
            c.ret(3, 1);
        }
        "SetRect" => {
            if let Some(r) = c.arg_at::<Rect>(0) {
                r.left().set(c.arg(1) as i32);
                r.top().set(c.arg(2) as i32);
                r.right().set(c.arg(3) as i32);
                r.bottom().set(c.arg(4) as i32);
            }
            c.ret(5, 1);
        }
        "CreateWindowExA" => {
            // (ex style, class, title, style, x, y, width, height, parent, menu, instance, param)
            let class = c.arg(1);
            let class_name = if class < 0x1_0000 { format!("#{class}") } else { String::from_utf8_lossy(&bridge::windows::read_str(class)).into_owned() };
            let title = c.arg_str(2).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
            let (width, height) = (c.arg(6), c.arg(7));
            let window_proc = u.classes.iter().find(|k| k.name.eq_ignore_ascii_case(&class_name)).map(|k| k.window_proc);
            let Some(window_proc) = window_proc else {
                eprintln!("gorky17: warning: CreateWindowExA: no window class \"{class_name}\"");
                c.ret(12, 0);
                return true;
            };
            if u.main_window().is_some() {
                eprintln!("gorky17: warning: CreateWindowExA: a second window (only one Mac window so far)");
                c.ret(12, 0);
                return true;
            }
            let (reply, answer) = std::sync::mpsc::channel();
            window::request(Request::Create { width, height, reply });
            if answer.recv() != Ok(true) {
                c.ret(12, 0);
                return true;
            }
            eprintln!("gorky17: window \"{title}\": {width}x{height}");
            drop((title, class_name, answer));
            u.windows.push(Some(Win { window_proc, width, height, style: c.arg(3), ex_style: c.arg(0), user_data: 0 }));
            let hwnd = WINDOW_HANDLES + 4 * (u.windows.len() as u32 - 1);
            // WM_CREATE with a CREATESTRUCTA (48 bytes, on the game's stack): the arguments in
            // reverse order. -1 from the window procedure means "don't create".
            let (style, ex_style, x, y) = (c.arg(3), c.arg(0), c.arg(4), c.arg(5));
            let fields = [c.arg(11), c.arg(10), c.arg(9), c.arg(8), height, width, y, x, style, c.arg(2), class, ex_style];
            let result = c.with_stack_words(&fields, |c, create| call_window_proc(c, window_proc, hwnd, WM_CREATE, 0, create));
            if result == u32::MAX {
                crate::state().user32.windows[((hwnd - WINDOW_HANDLES) / 4) as usize] = None;
                window::request(Request::Destroy);
                c.ret(12, 0);
                return true;
            }
            c.ret(12, hwnd);
        }
        "ShowWindow" => {
            // (window, how): shown unless SW_HIDE (0); sends WM_SHOWWINDOW and WM_SIZE.
            let (hwnd, how) = (c.arg(0), c.arg(1));
            let Some(w) = u.window(hwnd) else {
                c.ret(2, 0);
                return true;
            };
            let (window_proc, size) = (w.window_proc, w.height << 16 | w.width);
            if how != 0 {
                window::request(Request::Show);
                if crate::state().test_picture {
                    // Checking the display: the test picture for 15 s before the game goes on.
                    eprintln!("gorky17: showing the test picture for 15 s");
                    crate::platform::mac::display::submit_picture(crate::platform::mac::display::test_picture());
                    std::thread::sleep(std::time::Duration::from_secs(15));
                }
                if crate::state().clock.is_deterministic() || window::background() {
                    u.post_activation(hwnd, true);
                }
            }
            call_window_proc(c, window_proc, hwnd, WM_SHOWWINDOW, (how != 0) as u32, 0);
            call_window_proc(c, window_proc, hwnd, WM_SIZE, 0, size);
            c.ret(2, 0); // it wasn't visible before
        }
        "UpdateWindow" => {
            // Would send WM_PAINT for a damaged window; the game paints with DirectDraw.
            c.ret(1, 1);
        }
        "WaitMessage" => {
            // (): sleeps until a message is waiting. The game calls it while it is paused
            // (game_tick, f_00403f60: inactive, after WM_ACTIVATEAPP 0) until it is activated
            // again, e.g. when the player clicks the window. It sleeps until the window posts an
            // event, and returns once one became a message, or once the close button set the
            // quit state (which posts no message), so the game's message pump ends the game.
            // Deterministic runs are always active and never wait (the clock moves only by the
            // game's own calls). While it sleeps, the game is paused, and so are its sounds
            // (miles.rs).
            if !crate::state().clock.is_deterministic() {
                let mut paused_at = None;
                loop {
                    u.collect_events();
                    if !u.queue.is_empty() || bridge::program::QUIT.get() != 0 {
                        break;
                    }
                    if paused_at.is_none() {
                        paused_at = Some(crate::state().clock.now());
                        crate::platform::miles::game_paused();
                    }
                    window::wait_events();
                }
                if let Some(t) = paused_at {
                    crate::platform::miles::game_resumed(crate::state().clock.now().saturating_sub(t));
                }
            }
            c.ret(0, 1);
        }
        "PeekMessageA" => {
            // (message out, window, first, last, flags): the next message in the range (0, 0:
            // any), removed with PM_REMOVE. MSG: window, message, wParam, lParam, time, point.
            let (out, first, last, flags) = (c.arg_at::<Msg>(0), c.arg(2), c.arg(3), c.arg(4));
            u.collect_events();
            let wanted = |m: u32| (first == 0 && last == 0) || (first..=last).contains(&m);
            let found = u.queue.iter().position(|m| wanted(m[1]));
            let result = match found {
                Some(i) => {
                    let m = if flags & PM_REMOVE != 0 { u.queue.remove(i).unwrap() } else { u.queue[i] };
                    if let Some(out) = out {
                        out.window().set(m[0]);
                        out.message().set(m[1]);
                        out.wparam().set(m[2]);
                        out.lparam().set(m[3]);
                        out.time().set(crate::state().clock.ticks());
                        out.point().x().set(0);
                        out.point().y().set(0);
                    }
                    1
                }
                None => 0,
            };
            c.ret(5, result);
        }
        "TranslateMessage" => {
            // (MSG): a key press that types a character gets its WM_CHAR (WM_SYSCHAR with Alt)
            // posted, to come next. Returns whether it translated.
            let Some(m) = c.arg_at::<Msg>(0) else { c.fatal("TranslateMessage without a message") };
            let (hwnd, message, wparam, lparam) = (m.window().get(), m.message().get(), m.wparam().get(), m.lparam().get());
            let translated = match u.input.take_char(message, wparam, lparam) {
                Some([cm, cw, cl]) => {
                    u.queue.push_front([hwnd, cm, cw, cl]);
                    1
                }
                None => 0,
            };
            c.ret(1, translated);
        }
        "DispatchMessageA" => {
            let Some(m) = c.arg_at::<Msg>(0) else { c.fatal("DispatchMessageA without a message") };
            let (hwnd, message, wparam, lparam) = (m.window().get(), m.message().get(), m.wparam().get(), m.lparam().get());
            let result = match u.window(hwnd).map(|w| w.window_proc) {
                Some(window_proc) => call_window_proc(c, window_proc, hwnd, message, wparam, lparam),
                None => 0,
            };
            c.ret(1, result);
        }
        "SendMessageA" => {
            let (hwnd, message, wparam, lparam) = (c.arg(0), c.arg(1), c.arg(2), c.arg(3));
            let result = match u.window(hwnd).map(|w| w.window_proc) {
                Some(window_proc) => call_window_proc(c, window_proc, hwnd, message, wparam, lparam),
                None => 0,
            };
            c.ret(4, result);
        }
        "PostMessageA" => {
            let m = [c.arg(0), c.arg(1), c.arg(2), c.arg(3)];
            u.queue.push_back(m);
            c.ret(4, 1);
        }
        "DefWindowProcA" => {
            // What Windows does with a message the game doesn't handle: nothing that matters
            // here (WM_NCCREATE must say yes).
            let message = c.arg(1);
            c.ret(4, (message == WM_NCCREATE) as u32);
        }
        "GetForegroundWindow" => {
            let active = crate::state().clock.is_deterministic() || window::background() || window::game_active();
            let result = if active { u.main_window().unwrap_or(0) } else { 0 };
            c.ret(0, result);
        }
        "ShowCursor" => {
            let show = c.arg(0) != 0;
            u.cursor_count += if show { 1 } else { -1 };
            if u.cursor_count == 0 || u.cursor_count == -1 {
                window::request(Request::CursorVisible(u.cursor_count >= 0));
            }
            c.ret(1, u.cursor_count as u32);
        }
        "GetCursorPos" => {
            // (point): the mouse in screen coordinates: the game's window covers its 640x480
            // screen, so the point in the picture (input.rs; the centre until it moves).
            u.collect_events();
            let (x, y) = u.input.mouse;
            if let Some(p) = c.arg_at::<Point>(0) {
                p.x().set(x as i32);
                p.y().set(y as i32);
            }
            c.ret(1, 1);
        }
        "GetAsyncKeyState" => {
            // (virtual key): bit 15 while the key or mouse button is held.
            u.collect_events();
            let vk = c.arg(0);
            c.ret(1, u.input.async_key_state(vk));
        }
        "ScreenToClient" | "ClientToScreen" => {
            // (window, point): the game's window covers its whole 640x480 screen at 0,0 (the Mac
            // window is that screen), so the coordinates stay the same.
            c.ret(2, 1);
        }
        "ClipCursor" => {
            // Keeps the cursor inside a rectangle; accepted, no effect: the window holds the
            // cursor by itself while the game is played, not in its menus (trap.rs).
            c.ret(1, 1);
        }
        "GetClientRect" | "GetWindowRect" => {
            let (hwnd, rect) = (c.arg(0), c.arg_at::<Rect>(1));
            let result = match u.window(hwnd) {
                Some(w) => {
                    if let Some(r) = rect {
                        r.left().set(0);
                        r.top().set(0);
                        r.right().set(w.width as i32);
                        r.bottom().set(w.height as i32);
                    }
                    1
                }
                None => 0,
            };
            c.ret(2, result);
        }
        "GetWindowLongA" | "SetWindowLongA" => {
            // (window, index[, value]): the window's style, extended style, window procedure,
            // user data; Set returns the old value.
            let set = function == "SetWindowLongA";
            let (hwnd, index, value) = (c.arg(0), c.arg(1) as i32, if set { c.arg(2) } else { 0 });
            let n = if set { 3 } else { 2 };
            let Some(w) = u.window_mut(hwnd) else {
                c.ret(n, 0);
                return true;
            };
            let field = match index {
                GWL_WNDPROC => &mut w.window_proc,
                GWL_STYLE => &mut w.style,
                GWL_EXSTYLE => &mut w.ex_style,
                GWL_USERDATA => &mut w.user_data,
                GWL_HINSTANCE if !set => {
                    c.ret(n, bridge::windows::INSTANCE);
                    return true;
                }
                _ => {
                    eprintln!("gorky17: warning: {function}: index {index} not known yet");
                    c.ret(n, 0);
                    return true;
                }
            };
            let old = *field;
            if set {
                *field = value;
                if crate::state().trace && index == GWL_STYLE {
                    eprintln!("  window style {old:#x} -> {value:#x}");
                }
            }
            c.ret(n, old);
        }
        "SetWindowPos" => {
            // (window, insert after, x, y, width, height, flags). The Mac window keeps its
            // place; a new size is kept and sent as WM_SIZE (Windows' DefWindowProc does that).
            // The screen is 640x480, so full screen (style WS_POPUP, the screen's size) is the
            // same size as the window; real full screen on the Mac comes with the picture.
            let (hwnd, width, height, flags) = (c.arg(0), c.arg(4), c.arg(5), c.arg(6));
            let Some(w) = u.window_mut(hwnd) else {
                c.ret(7, 0);
                return true;
            };
            let resized = flags & SWP_NOSIZE == 0 && (width, height) != (w.width, w.height);
            if resized {
                eprintln!("gorky17: warning: SetWindowPos: {width}x{height}; the Mac window stays {}x{} for now", w.width, w.height);
                (w.width, w.height) = (width, height);
            }
            let (window_proc, size) = (w.window_proc, w.height << 16 | w.width);
            if resized {
                call_window_proc(c, window_proc, hwnd, WM_SIZE, 0, size);
            }
            c.ret(7, 1);
        }
        "InvalidateRect" => {
            // (window, rectangle, erase): would lead to WM_PAINT; the game draws with DirectDraw.
            c.ret(3, 1);
        }
        "DestroyWindow" => {
            let hwnd = c.arg(0);
            let i = hwnd.wrapping_sub(WINDOW_HANDLES) / 4;
            let ok = u.windows.get_mut(i as usize).and_then(|w| w.take()).is_some();
            if ok {
                window::request(Request::Destroy);
            }
            c.ret(1, ok as u32);
        }
        _ => return false,
    }
    true
}
