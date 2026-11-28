//! Windows structures the stand-ins read and write, as Windows lays them out (32-bit).

use bridge_macros::game_struct;

/// SYSTEMTIME: a calendar date and time (GetLocalTime).
#[game_struct]
pub struct SystemTime {
    #[at(0x0)]
    year: u16,
    /// 1 to 12.
    #[at(0x2)]
    month: u16,
    /// 0 (Sunday) to 6.
    #[at(0x4)]
    day_of_week: u16,
    /// 1 to 31.
    #[at(0x6)]
    day: u16,
    #[at(0x8)]
    hour: u16,
    #[at(0xa)]
    minute: u16,
    #[at(0xc)]
    second: u16,
    #[at(0xe)]
    milliseconds: u16,
}

/// RECT: a rectangle, right and bottom outside it.
#[game_struct]
pub struct Rect {
    #[at(0x0)]
    left: i32,
    #[at(0x4)]
    top: i32,
    #[at(0x8)]
    right: i32,
    #[at(0xc)]
    bottom: i32,
}

/// POINT.
#[game_struct]
pub struct Point {
    #[at(0x0)]
    x: i32,
    #[at(0x4)]
    y: i32,
}

/// MSG: a window message (PeekMessageA, TranslateMessage, DispatchMessageA).
#[game_struct]
pub struct Msg {
    #[at(0x0)]
    window: u32,
    #[at(0x4)]
    message: u32,
    #[at(0x8)]
    wparam: u32,
    #[at(0xc)]
    lparam: u32,
    /// When it was posted (GetTickCount's milliseconds).
    #[at(0x10)]
    time: u32,
    /// The mouse then, in screen coordinates.
    #[at(0x14, inline)]
    point: Point,
}

/// WNDCLASSEXA: a window class (RegisterClassExA).
#[game_struct]
pub struct WndClassEx {
    /// Its size in bytes (48).
    #[at(0x0)]
    size: u32,
    #[at(0x4)]
    style: u32,
    /// The window procedure (stdcall: window, message, wParam, lParam).
    #[at(0x8)]
    window_proc: u32,
    /// The class name: a string, or an atom (below 0x10000).
    #[at(0x28)]
    class_name: u32,
}
