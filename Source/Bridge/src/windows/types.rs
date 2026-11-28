//! Windows structures the stand-ins read and write, as Windows lays them out (32-bit).

use super::WindowsData;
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

/// STARTUPINFOA: how the program was started (GetStartupInfoA).
#[game_struct]
pub struct StartupInfo {
    /// Its size in bytes (`STARTUPINFO_SIZE`).
    #[at(0x0)]
    size: u32,
}
pub const STARTUPINFO_SIZE: u32 = 68;

/// CPINFO: a code page's character sizes (GetCPInfo).
#[game_struct]
pub struct CpInfo {
    /// The most bytes one character takes.
    #[at(0x0)]
    max_char_size: u32,
    /// The character for one that can't be converted (two bytes; the second 0 for a one-byte page).
    #[at(0x4)]
    default_char: u16,
    /// Ranges of lead bytes (12 bytes, pairs, zero-terminated): none for a one-byte page.
    #[at(0x6)]
    lead_bytes: u8,
}
pub const CPINFO_SIZE: u32 = 20;

/// WIN32_FIND_DATAA: a file found by FindFirstFileA / FindNextFileA (`FIND_DATA_SIZE` bytes).
#[game_struct]
pub struct FindData {
    #[at(0x0)]
    attributes: u32,
    /// FILETIMEs: 100-nanosecond steps since 1601-01-01 (UTC).
    #[at(0x4)]
    creation_time: u64,
    #[at(0xc)]
    last_access_time: u64,
    #[at(0x14)]
    last_write_time: u64,
    #[at(0x1c)]
    size_high: u32,
    #[at(0x20)]
    size_low: u32,
    /// The name (`MAX_PATH` bytes, zero-terminated).
    #[at(0x2c)]
    file_name: u8,
}
pub const FIND_DATA_SIZE: u32 = 320;
/// The longest path Windows takes, with its terminating zero.
pub const MAX_PATH: u32 = 260;

impl WindowsData for SystemTime {}
impl WindowsData for Rect {}
impl WindowsData for Point {}
impl WindowsData for Msg {}
impl WindowsData for WndClassEx {}
impl WindowsData for StartupInfo {}
impl WindowsData for CpInfo {}
impl WindowsData for FindData {}
