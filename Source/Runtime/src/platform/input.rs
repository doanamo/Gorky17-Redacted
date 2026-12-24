//! Mouse and keyboard as Windows messages, the way the game reads them (Runtime/Platform.md,
//! "Mouse and keyboard"): its window procedure hands keyboard (0x100-0x105) and mouse
//! (0x200-0x209) messages to `f_00404110`, which copies message, wParam and lParam into its own
//! input queue. So every detail Windows puts into those three numbers counts.
//!
//! `Input` keeps what Windows keeps (mouse position and buttons, which keys are down, the last
//! click for double-clicks) and turns each event into the message Windows would post. It works
//! the same for the Mac's events (window.rs, real time) and for a script (deterministic runs);
//! user32.rs posts the results to the game's window.

use bridge::windows::user32::*;
use crate::platform::keys::{self, WinKey};
use std::collections::VecDeque;
use winit::keyboard::KeyCode;

/// Per button (left, right, middle): its MK_* flag and its DOWN message (UP is +1, DBLCLK +2).
const BUTTONS: [(u32, u32); 3] = [(MK_LBUTTON, WM_LBUTTONDOWN), (MK_RBUTTON, WM_RBUTTONDOWN), (MK_MBUTTON, WM_MBUTTONDOWN)];
/// Windows' defaults: a second click within 500 ms (GetDoubleClickTime) and inside a 4x4 pixel
/// box around the first (SM_CXDOUBLECLK, SM_CYDOUBLECLK) is a double-click. Only for windows
/// whose class asks for them (CS_DBLCLKS): the game's does (style 0xb).
const DOUBLE_CLICK_MS: u32 = 500;
const DOUBLE_CLICK_BOX: u32 = 2;

/// A message for the game's window: message, wParam, lParam.
pub type Message = [u32; 3];

/// Two-finger trackpad or mouse wheel scrolling. Positive moves a list toward its start (up,
/// left), as content follows the fingers; macOS has already applied its scroll direction.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Scroll {
    /// The trackpad's movement in the game's pixels (x, y).
    pub pixels: (f32, f32),
    /// A mouse wheel's lines, a row each (x, y).
    pub lines: (f32, f32),
}

impl Scroll {
    pub fn add(&mut self, other: Scroll) {
        self.pixels.0 += other.pixels.0;
        self.pixels.1 += other.pixels.1;
        self.lines.0 += other.lines.0;
        self.lines.1 += other.lines.1;
    }

    /// The vertical movement in pixels for a list whose rows are `pitch` apart.
    pub fn vertical(&self, pitch: f32) -> f32 {
        self.pixels.1 + self.lines.1 * pitch
    }
}

pub struct Input {
    /// Where the mouse is, in the game's 640x480 screen. It starts at the centre.
    pub mouse: (u32, u32),
    /// Buttons held, as MK_* flags.
    buttons: u32,
    /// Keys held, by scan code + 0x100 for extended keys.
    down: [bool; 0x200],
    /// How many held keys have each virtual-key code (left and right Shift share one).
    vk_held: [u8; 256],
    /// The last button press (button, time in ms, x, y), for double-clicks.
    last_click: Option<(u8, u32, u32, u32)>,
    /// Characters typed with key presses not yet translated (TranslateMessage): the key
    /// message's wParam and lParam, and the character.
    chars: VecDeque<(u32, u32, u32)>,
    /// Scrolling not yet taken by a tick (scroll_pan.rs). Windows' WM_MOUSEWHEEL would reach no
    /// one: the game copies only the messages up to 0x209 into its queue.
    pub scroll: Scroll,
}

impl Default for Input {
    fn default() -> Self {
        Input { mouse: (320, 240), buttons: 0, down: [false; 0x200], vk_held: [0; 256], last_click: None, chars: VecDeque::new(), scroll: Scroll::default() }
    }
}

impl Input {
    fn held(&self, vk: u32) -> bool {
        self.vk_held[(vk & 0xff) as usize] > 0
    }

    /// The MK_* flags: buttons held, Shift, Ctrl.
    fn mk(&self) -> u32 {
        self.buttons | if self.held(VK_SHIFT) { MK_SHIFT } else { 0 } | if self.held(VK_CONTROL) { MK_CONTROL } else { 0 }
    }

    fn point(&self) -> u32 {
        self.mouse.0 | self.mouse.1 << 16
    }

    /// The mouse moved.
    pub fn mouse_move(&mut self, x: u32, y: u32) -> Message {
        self.mouse = (x, y);
        [WM_MOUSEMOVE, self.mk(), self.point()]
    }

    /// A mouse button (0 left, 1 right, 2 middle) went down or up, at `time` ms.
    pub fn mouse_button(&mut self, button: u8, pressed: bool, time: u32) -> Message {
        let (flag, down_message) = BUTTONS[button as usize];
        let (x, y) = self.mouse;
        if !pressed {
            self.buttons &= !flag;
            return [down_message + 1, self.mk(), self.point()];
        }
        self.buttons |= flag;
        let double = matches!(self.last_click, Some((b, t, px, py))
            if b == button && time.wrapping_sub(t) <= DOUBLE_CLICK_MS && x.abs_diff(px) <= DOUBLE_CLICK_BOX && y.abs_diff(py) <= DOUBLE_CLICK_BOX);
        // After a double-click the next press starts over, as on Windows.
        self.last_click = if double { None } else { Some((button, time, x, y)) };
        [down_message + if double { 2 } else { 0 }, self.mk(), self.point()]
    }

    /// A key went down (again, while held: a repeat) or up. `text` is the character it types,
    /// handed out later by `take_char` (TranslateMessage). None for keys a PC keyboard lacks.
    pub fn key(&mut self, code: KeyCode, pressed: bool, text: Option<char>) -> Option<Message> {
        let key: WinKey = keys::windows_key(code)?;
        let index = (key.scan | (key.extended as u32) << 8) as usize;
        let was_down = self.down[index];
        self.down[index] = pressed;
        let count = &mut self.vk_held[key.vk as usize];
        match (was_down, pressed) {
            (false, true) => *count += 1,
            (true, false) => *count -= 1,
            _ => {}
        }
        let is_alt = key.vk == VK_MENU;
        // With Alt held (or for Alt itself) Windows sends the SYS messages; Ctrl+Alt is AltGr
        // on many layouts and stays a normal key.
        let alt = (self.held(VK_MENU) || is_alt && pressed) && !self.held(VK_CONTROL);
        let sys = alt || is_alt;
        let message = match (pressed, sys) {
            (true, false) => WM_KEYDOWN,
            (true, true) => WM_SYSKEYDOWN,
            (false, false) => WM_KEYUP,
            (false, true) => WM_SYSKEYUP,
        };
        let lparam = keys::key_lparam(key, alt, was_down || !pressed, !pressed);
        if let (true, Some(c)) = (pressed, text.and_then(windows_char)) {
            self.chars.push_back((key.vk, lparam, c));
        }
        Some([message, key.vk, lparam])
    }

    /// The character a key press typed (TranslateMessage on that press): WM_CHAR, or WM_SYSCHAR
    /// with Alt.
    pub fn take_char(&mut self, message: u32, wparam: u32, lparam: u32) -> Option<Message> {
        if message != WM_KEYDOWN && message != WM_SYSKEYDOWN {
            return None;
        }
        let i = self.chars.iter().position(|&(w, l, _)| w == wparam && l == lparam)?;
        let (_, _, c) = self.chars.remove(i)?;
        let char_message = if message == WM_SYSKEYDOWN { WM_SYSCHAR } else { WM_CHAR };
        Some([char_message, c, lparam])
    }

    /// GetAsyncKeyState: bit 15 while the key with this virtual-key code is held.
    pub fn async_key_state(&self, vk: u32) -> u32 {
        let held = match vk {
            0x01 => self.buttons & 0x01 != 0,
            0x02 => self.buttons & 0x02 != 0,
            0x04 => self.buttons & 0x10 != 0,
            _ => self.held(vk),
        };
        if held { 0x8000 } else { 0 }
    }
}

/// A typed character as the game's Windows (an ANSI program) gets it in WM_CHAR: ASCII and the
/// control characters keys type (Enter 0x0d, Backspace 0x08, Tab 0x09, Escape 0x1b) as they
/// are; other characters only if they are in Latin-1 (the game's own code page, Polish
/// Windows-1250, differs above 0x7f; its texts are English, so this waits until needed).
fn windows_char(c: char) -> Option<u32> {
    let c = c as u32;
    match c {
        0x08 | 0x09 | 0x0d | 0x1b | 0x20..=0x7e => Some(c),
        0xa0..=0xff => Some(c),
        _ => None,
    }
}

/// One action of an input script (`--input`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Move(u32, u32),
    Button(u8, bool),
    Key(KeyCode, bool),
    /// A key pressed (true) or released that types this character (`type`): the key is the
    /// character's own letter or digit, else the minus key, and only the character matters.
    Char(char, bool),
    /// The window's close button.
    Close,
    /// The width frames on the location get from now (widescreen.rs, `set_wanted_width`), as
    /// entering or leaving full screen does.
    Width(u32),
    /// Ctrl+Cmd+F: the window enters or leaves full screen (window.rs). Only in a shown window
    /// (`--background` keeps it hidden).
    Fullscreen,
    /// Two fingers moved on the trackpad by this many of the game's pixels (x, y).
    Scroll(i32, i32),
    /// Not an input: the script goes on once this has happened, its frames counted from there.
    Wait(Event),
}

/// What an input script can wait for (`wait`); testing/script_events.rs tells when.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// The heroes' next turn starts.
    Turn,
    /// The game takes the player's input: no dialogue, menu or enemies' turn, no unit acting.
    Ready,
}

/// One scripted action and when it applies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    /// Applied once this frame has been flipped (ddraw.rs, Flip)...
    pub frame: u32,
    /// ...and, with `video`, only once a video plays too (videos flip no frames).
    pub in_video: bool,
    /// The script line it comes from (1-based).
    pub line: usize,
    pub action: Action,
}

/// Reads an input script: one action per line, `<frame> [video] <action>`, applied when that
/// frame is flipped (ddraw.rs, Flip), so deterministic runs get the same input at the same point:
///   `move X Y`                      the mouse to X,Y of the screen (640x480; up to 960 wide)
///   `down|up|click left|right|middle`  a button pressed, released, or both
///   `keydown|keyup|key NAME`        a key (keys.rs, key_by_name) pressed, released, or both
///   `type TEXT`                     the rest of the line typed on that frame (any characters,
///                                   `_` and capitals too; e.g. a console command), each a key
///                                   pressed and released
///   `close`                         the window's close button (WM_CLOSE)
///   `width W`                       frames W wide from now (640 to the surfaces' width), as
///                                   entering (or leaving: 640) full screen does
///   `scroll DX DY`                  two fingers moved on the trackpad by DX, DY of the game's
///                                   pixels (positive: right, down; the list moves with them)
/// With `video` the action waits, after its frame, until a video is playing (amstream.rs):
/// `200 video key escape` skips the video that starts after frame 200.
/// `wait turn` (no frame before it) holds the rest back until the heroes' next turn starts after
/// the action before it, `wait ready` until the game takes the player's input again
/// (testing/script_events.rs). The frames after a `wait` count from the frame it ended at.
/// `#` starts a comment. Frames must not go backwards, but for a `wait`.
pub fn parse_script(text: &str) -> Result<Vec<Step>, String> {
    let mut actions = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let bad = |why: &str| format!("line {}: {why}: {line}", n + 1);
        let words: Vec<&str> = line.split_whitespace().collect();
        if words[0] == "wait" {
            let event = match words[1..] {
                ["turn"] => Event::Turn,
                ["ready"] => Event::Ready,
                _ => return Err(bad("wait for turn or ready")),
            };
            actions.push(Step { frame: 0, in_video: false, line: n + 1, action: Action::Wait(event) });
            continue;
        }
        let frame: u32 = words[0].parse().map_err(|_| bad("no frame number"))?;
        if actions.last().is_some_and(|s: &Step| s.frame > frame) {
            return Err(bad("frames go backwards"));
        }
        let in_video = words.get(1) == Some(&"video");
        let words: Vec<&str> = if in_video { [&words[..1], &words[2..]].concat() } else { words };
        let number = |i: usize| words.get(i).and_then(|w| w.parse::<u32>().ok()).ok_or_else(|| bad("missing number"));
        let signed = |i: usize| words.get(i).and_then(|w| w.parse::<i32>().ok()).ok_or_else(|| bad("missing number"));
        let button = || match words.get(2) {
            Some(&"left") => Ok(0u8),
            Some(&"right") => Ok(1),
            Some(&"middle") => Ok(2),
            _ => Err(bad("button must be left, right or middle")),
        };
        let key = || words.get(2).and_then(|w| keys::key_by_name(w)).ok_or_else(|| bad("unknown key"));
        let mut push = |action: Action| actions.push(Step { frame, in_video, line: n + 1, action });
        match words.get(1).copied() {
            Some("move") => {
                let (x, y) = (number(2)?, number(3)?);
                // Up to the widest widescreen frame (widescreen.rs); the game sees what it gets.
                if x >= crate::game::widescreen::WIDEST || y >= 480 {
                    return Err(bad("outside the screen (960x480 at most)"));
                }
                push(Action::Move(x, y));
            }
            Some("down") => push(Action::Button(button()?, true)),
            Some("up") => push(Action::Button(button()?, false)),
            Some("click") => {
                let b = button()?;
                push(Action::Button(b, true));
                push(Action::Button(b, false));
            }
            Some("close") => push(Action::Close),
            Some("width") => push(Action::Width(number(2)?)),
            Some("fullscreen") => push(Action::Fullscreen),
            Some("scroll") => push(Action::Scroll(signed(2)?, signed(3)?)),
            Some("keydown") => push(Action::Key(key()?, true)),
            Some("keyup") => push(Action::Key(key()?, false)),
            Some("key") => {
                let k = key()?;
                push(Action::Key(k, true));
                push(Action::Key(k, false));
            }
            Some("type") => {
                let text = line.splitn(2, "type").nth(1).unwrap_or("").trim();
                if text.is_empty() {
                    return Err(bad("nothing to type"));
                }
                for ch in text.chars() {
                    push(Action::Char(ch, true));
                    push(Action::Char(ch, false));
                }
            }
            _ => return Err(bad("unknown action")),
        }
    }
    Ok(actions)
}

/// The key that carries a typed character (`type`): its own letter or digit key, else minus.
pub fn char_key(ch: char) -> KeyCode {
    let lower = ch.to_ascii_lowercase();
    match lower {
        ' ' => KeyCode::Space,
        'a'..='z' | '0'..='9' => keys::key_by_name(&lower.to_string()).unwrap_or(KeyCode::Minus),
        _ => KeyCode::Minus,
    }
}

/// The character a scripted key types (no Shift): lower-case letters, digits, Enter, Space,
/// Tab, Backspace, Escape.
pub fn script_char(code: KeyCode) -> Option<char> {
    let key = keys::windows_key(code)?;
    match key.vk {
        0x41..=0x5a => Some((key.vk as u8 + 0x20) as char),
        0x30..=0x39 | 0x20 if !key.extended => Some(key.vk as u8 as char),
        0x0d if !key.extended => Some('\r'),
        0x09 => Some('\t'),
        0x08 => Some('\u{8}'),
        0x1b => Some('\u{1b}'),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_messages() {
        let mut i = Input::default();
        assert_eq!(i.mouse, (320, 240));
        assert_eq!(i.mouse_move(100, 200), [0x200, 0, 100 | 200 << 16]);
        assert_eq!(i.mouse_button(0, true, 1000), [0x201, 1, 100 | 200 << 16]); // MK_LBUTTON
        assert_eq!(i.mouse_move(101, 200), [0x200, 1, 101 | 200 << 16]); // dragging
        assert_eq!(i.mouse_button(0, false, 1100), [0x202, 0, 101 | 200 << 16]);
        // A second press within 500 ms and 2 pixels: a double-click; a third starts over.
        assert_eq!(i.mouse_button(0, true, 1200)[0], 0x203);
        i.mouse_button(0, false, 1250);
        assert_eq!(i.mouse_button(0, true, 1300)[0], 0x201);
        i.mouse_button(0, false, 1350);
        // Too late for a double-click.
        assert_eq!(i.mouse_button(0, true, 1900)[0], 0x201);
        i.mouse_button(0, false, 1950);
        // Right button with Shift held.
        i.key(KeyCode::ShiftLeft, true, None);
        assert_eq!(i.mouse_button(1, true, 5000), [0x204, 0x02 | 0x04, 101 | 200 << 16]);
        assert_eq!(i.mouse_button(1, false, 5050), [0x205, 0x04, 101 | 200 << 16]);
    }

    #[test]
    fn wheel_lines_are_rows() {
        // A wheel's lines count a row each; the trackpad's pixels add to them, sideways ignored.
        let mut s = Scroll { pixels: (0.0, 0.0), lines: (0.0, -2.0) };
        assert_eq!(s.vertical(46.0), -92.0);
        s.add(Scroll { pixels: (-10.0, 5.0), lines: (1.0, 0.0) });
        assert_eq!(s.vertical(46.0), -87.0);
    }

    #[test]
    fn scripts() {
        let s = parse_script("# the menu\n100 move 320 300\n120 click left # options\n130 key escape\n").unwrap();
        let step = |frame, line, action| Step { frame, in_video: false, line, action };
        assert_eq!(
            s,
            [
                step(100, 2, Action::Move(320, 300)),
                step(120, 3, Action::Button(0, true)),
                step(120, 3, Action::Button(0, false)),
                step(130, 4, Action::Key(KeyCode::Escape, true)),
                step(130, 4, Action::Key(KeyCode::Escape, false)),
            ]
        );
        let v = parse_script("200 video key escape").unwrap();
        let esc = |pressed| Step { frame: 200, in_video: true, line: 1, action: Action::Key(KeyCode::Escape, pressed) };
        assert_eq!(v, [esc(true), esc(false)]);
        assert!(parse_script("5 move 960 0").is_err());
        assert!(parse_script("9 key a\n8 key b").is_err());
        assert!(parse_script("1 jump").is_err());
        let w = parse_script("270 click left\nwait turn # the battle\n10 move 1 2\nwait ready").unwrap();
        assert_eq!(w[2..], [step(0, 2, Action::Wait(Event::Turn)), step(10, 3, Action::Move(1, 2)), step(0, 4, Action::Wait(Event::Ready))]);
        assert!(parse_script("wait").is_err());
        assert!(parse_script("wait lunch").is_err());
        assert_eq!(parse_script("7 scroll -3 40").unwrap()[0].action, Action::Scroll(-3, 40));
        assert!(parse_script("7 scroll 3").is_err());
        assert_eq!((script_char(KeyCode::KeyN), script_char(KeyCode::Enter), script_char(KeyCode::F1)), (Some('n'), Some('\r'), None));
    }

    #[test]
    fn typed_text() {
        let s = parse_script("300 type level 01__port_bulldozer # the first battle").unwrap();
        let text: String = s.iter().filter_map(|st| match st.action { Action::Char(c, true) => Some(c), _ => None }).collect();
        assert_eq!(text, "level 01__port_bulldozer");
        assert_eq!(s.len(), 2 * text.len());
        assert_eq!(s[1], Step { frame: 300, in_video: false, line: 1, action: Action::Char('l', false) });
        assert_eq!((char_key('M'), char_key('7'), char_key(' '), char_key('_')), (KeyCode::KeyM, KeyCode::Digit7, KeyCode::Space, KeyCode::Minus));
        assert!(parse_script("1 type   ").is_err());
    }

    #[test]
    fn keyboard_messages() {
        let mut i = Input::default();
        // A pressed: WM_KEYDOWN 'A', scan code 0x1e; held: repeats with bit 30; released.
        assert_eq!(i.key(KeyCode::KeyA, true, Some('a')), Some([0x100, 0x41, 0x001e_0001]));
        assert_eq!(i.key(KeyCode::KeyA, true, Some('a')), Some([0x100, 0x41, 0x401e_0001]));
        assert_eq!(i.key(KeyCode::KeyA, false, None), Some([0x101, 0x41, 0xc01e_0001]));
        // TranslateMessage on each press gives its character, once.
        assert_eq!(i.take_char(0x100, 0x41, 0x001e_0001), Some([0x102, 'a' as u32, 0x001e_0001]));
        assert_eq!(i.take_char(0x100, 0x41, 0x001e_0001), None);
        assert_eq!(i.take_char(0x100, 0x41, 0x401e_0001), Some([0x102, 'a' as u32, 0x401e_0001]));
        // Alt: SYS messages, context bit 29; Alt+F4.
        assert_eq!(i.key(KeyCode::AltLeft, true, None), Some([0x104, 0x12, 0x2038_0001]));
        assert_eq!(i.key(KeyCode::F4, true, None), Some([0x104, 0x73, 0x203e_0001]));
        assert_eq!(i.key(KeyCode::F4, false, None), Some([0x105, 0x73, 0xe03e_0001]));
        assert_eq!(i.key(KeyCode::AltLeft, false, None), Some([0x105, 0x12, 0xc038_0001]));
        // An extended key; a key Windows doesn't have.
        assert_eq!(i.key(KeyCode::ArrowDown, true, None), Some([0x100, 0x28, 0x0150_0001]));
        assert_eq!(i.async_key_state(0x28), 0x8000);
        assert_eq!(i.async_key_state(0x26), 0);
        assert_eq!(i.key(KeyCode::Fn, true, None), None);
        // Characters: Enter types 0x0d; an emoji isn't an ANSI character.
        assert_eq!(windows_char('\r'), Some(0x0d));
        assert_eq!(windows_char('é'), Some(0xe9));
        assert_eq!(windows_char('😀'), None);
    }
}
