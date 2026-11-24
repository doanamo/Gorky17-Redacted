//! The Mac's keys as Windows reports them in keyboard messages (user32.rs): a virtual-key code
//! (wParam) and a PC keyboard scan code (lParam bits 16-23, bit 24 for "extended" keys).
//!
//! The game needs the scan code: its key table (filled by `f_00404c10`) is indexed by
//! scan code + 0x100 for extended keys, as Windows reports them for a PC keyboard (scan code
//! set 1). winit names keys by their position on the keyboard (`KeyCode`, the USB / W3C
//! names), so the mapping is by position too: the key where Q is on a US keyboard sends Q's
//! scan code, whatever the Mac's layout prints on it, as on Windows.

use winit::keyboard::KeyCode;

/// A key as Windows reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinKey {
    /// Virtual-key code (VK_*), the keyboard message's wParam.
    pub vk: u32,
    /// Scan code (set 1).
    pub scan: u32,
    /// An "extended" key (lParam bit 24): the second Ctrl and Alt, arrows, the block above them,
    /// keypad Enter and /, the Windows keys.
    pub extended: bool,
}

/// The Windows key for a Mac key, or None for keys a PC keyboard doesn't have (Fn, media keys).
pub fn windows_key(code: KeyCode) -> Option<WinKey> {
    use KeyCode::*;
    let k = |vk: u32, scan: u32| Some(WinKey { vk, scan, extended: false });
    let e = |vk: u32, scan: u32| Some(WinKey { vk, scan, extended: true });
    match code {
        Escape => k(0x1b, 0x01),
        Digit1 => k(0x31, 0x02),
        Digit2 => k(0x32, 0x03),
        Digit3 => k(0x33, 0x04),
        Digit4 => k(0x34, 0x05),
        Digit5 => k(0x35, 0x06),
        Digit6 => k(0x36, 0x07),
        Digit7 => k(0x37, 0x08),
        Digit8 => k(0x38, 0x09),
        Digit9 => k(0x39, 0x0a),
        Digit0 => k(0x30, 0x0b),
        Minus => k(0xbd, 0x0c),
        Equal => k(0xbb, 0x0d),
        Backspace => k(0x08, 0x0e),
        Tab => k(0x09, 0x0f),
        KeyQ => k(0x51, 0x10),
        KeyW => k(0x57, 0x11),
        KeyE => k(0x45, 0x12),
        KeyR => k(0x52, 0x13),
        KeyT => k(0x54, 0x14),
        KeyY => k(0x59, 0x15),
        KeyU => k(0x55, 0x16),
        KeyI => k(0x49, 0x17),
        KeyO => k(0x4f, 0x18),
        KeyP => k(0x50, 0x19),
        BracketLeft => k(0xdb, 0x1a),
        BracketRight => k(0xdd, 0x1b),
        Enter => k(0x0d, 0x1c),
        ControlLeft => k(0x11, 0x1d),
        KeyA => k(0x41, 0x1e),
        KeyS => k(0x53, 0x1f),
        KeyD => k(0x44, 0x20),
        KeyF => k(0x46, 0x21),
        KeyG => k(0x47, 0x22),
        KeyH => k(0x48, 0x23),
        KeyJ => k(0x4a, 0x24),
        KeyK => k(0x4b, 0x25),
        KeyL => k(0x4c, 0x26),
        Semicolon => k(0xba, 0x27),
        Quote => k(0xde, 0x28),
        Backquote => k(0xc0, 0x29),
        ShiftLeft => k(0x10, 0x2a),
        Backslash => k(0xdc, 0x2b),
        KeyZ => k(0x5a, 0x2c),
        KeyX => k(0x58, 0x2d),
        KeyC => k(0x43, 0x2e),
        KeyV => k(0x56, 0x2f),
        KeyB => k(0x42, 0x30),
        KeyN => k(0x4e, 0x31),
        KeyM => k(0x4d, 0x32),
        Comma => k(0xbc, 0x33),
        Period => k(0xbe, 0x34),
        Slash => k(0xbf, 0x35),
        ShiftRight => k(0x10, 0x36),
        NumpadMultiply => k(0x6a, 0x37),
        AltLeft => k(0x12, 0x38),
        Space => k(0x20, 0x39),
        CapsLock => k(0x14, 0x3a),
        F1 => k(0x70, 0x3b),
        F2 => k(0x71, 0x3c),
        F3 => k(0x72, 0x3d),
        F4 => k(0x73, 0x3e),
        F5 => k(0x74, 0x3f),
        F6 => k(0x75, 0x40),
        F7 => k(0x76, 0x41),
        F8 => k(0x77, 0x42),
        F9 => k(0x78, 0x43),
        F10 => k(0x79, 0x44),
        NumLock => e(0x90, 0x45),
        ScrollLock => k(0x91, 0x46),
        Numpad7 => k(0x67, 0x47),
        Numpad8 => k(0x68, 0x48),
        Numpad9 => k(0x69, 0x49),
        NumpadSubtract => k(0x6d, 0x4a),
        Numpad4 => k(0x64, 0x4b),
        Numpad5 => k(0x65, 0x4c),
        Numpad6 => k(0x66, 0x4d),
        NumpadAdd => k(0x6b, 0x4e),
        Numpad1 => k(0x61, 0x4f),
        Numpad2 => k(0x62, 0x50),
        Numpad3 => k(0x63, 0x51),
        Numpad0 => k(0x60, 0x52),
        NumpadDecimal => k(0x6e, 0x53),
        IntlBackslash => k(0xe2, 0x56),
        F11 => k(0x7a, 0x57),
        F12 => k(0x7b, 0x58),
        NumpadEnter => e(0x0d, 0x1c),
        ControlRight => e(0x11, 0x1d),
        NumpadDivide => e(0x6f, 0x35),
        PrintScreen => e(0x2c, 0x37),
        AltRight => e(0x12, 0x38),
        Home => e(0x24, 0x47),
        ArrowUp => e(0x26, 0x48),
        PageUp => e(0x21, 0x49),
        ArrowLeft => e(0x25, 0x4b),
        ArrowRight => e(0x27, 0x4d),
        End => e(0x23, 0x4f),
        ArrowDown => e(0x28, 0x50),
        PageDown => e(0x22, 0x51),
        Insert => e(0x2d, 0x52),
        Delete => e(0x2e, 0x53),
        SuperLeft => e(0x5b, 0x5b),
        SuperRight => e(0x5c, 0x5c),
        ContextMenu => e(0x5d, 0x5d),
        _ => None,
    }
}

/// A keyboard message's lParam: repeat count 1, scan code, extended flag, Alt held (context
/// code, bit 29), the key's previous state (bit 30: down before, so set for repeats and
/// releases) and the transition (bit 31: set when released).
pub fn key_lparam(key: WinKey, alt: bool, was_down: bool, released: bool) -> u32 {
    1 | key.scan << 16 | (key.extended as u32) << 24 | (alt as u32) << 29 | (was_down as u32) << 30 | (released as u32) << 31
}

/// A key by name, for scripted input (`--input`): a letter or digit, or escape, enter, space,
/// tab, backspace, up, down, left, right, shift, ctrl, alt, f1-f12.
pub fn key_by_name(name: &str) -> Option<KeyCode> {
    use KeyCode::*;
    let one = |c: char| -> Option<KeyCode> {
        Some(match c.to_ascii_lowercase() {
            'a' => KeyA, 'b' => KeyB, 'c' => KeyC, 'd' => KeyD, 'e' => KeyE, 'f' => KeyF, 'g' => KeyG,
            'h' => KeyH, 'i' => KeyI, 'j' => KeyJ, 'k' => KeyK, 'l' => KeyL, 'm' => KeyM, 'n' => KeyN,
            'o' => KeyO, 'p' => KeyP, 'q' => KeyQ, 'r' => KeyR, 's' => KeyS, 't' => KeyT, 'u' => KeyU,
            'v' => KeyV, 'w' => KeyW, 'x' => KeyX, 'y' => KeyY, 'z' => KeyZ,
            '0' => Digit0, '1' => Digit1, '2' => Digit2, '3' => Digit3, '4' => Digit4,
            '5' => Digit5, '6' => Digit6, '7' => Digit7, '8' => Digit8, '9' => Digit9,
            _ => return None,
        })
    };
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return one(c);
    }
    Some(match name {
        "escape" => Escape,
        "enter" => Enter,
        "space" => Space,
        "tab" => Tab,
        "backquote" => Backquote,
        "backspace" => Backspace,
        "up" => ArrowUp,
        "down" => ArrowDown,
        "left" => ArrowLeft,
        "right" => ArrowRight,
        "shift" => ShiftLeft,
        "ctrl" => ControlLeft,
        "alt" => AltLeft,
        "f1" => F1, "f2" => F2, "f3" => F3, "f4" => F4, "f5" => F5, "f6" => F6,
        "f7" => F7, "f8" => F8, "f9" => F9, "f10" => F10, "f11" => F11, "f12" => F12,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_codes_and_virtual_keys() {
        // Windows' own values (scan code set 1; VK_* from winuser.h).
        assert_eq!(windows_key(KeyCode::Escape), Some(WinKey { vk: 0x1b, scan: 0x01, extended: false }));
        assert_eq!(windows_key(KeyCode::KeyA), Some(WinKey { vk: 0x41, scan: 0x1e, extended: false }));
        assert_eq!(windows_key(KeyCode::F1), Some(WinKey { vk: 0x70, scan: 0x3b, extended: false }));
        assert_eq!(windows_key(KeyCode::ArrowUp), Some(WinKey { vk: 0x26, scan: 0x48, extended: true }));
        assert_eq!(windows_key(KeyCode::AltRight), Some(WinKey { vk: 0x12, scan: 0x38, extended: true }));
        assert_eq!(windows_key(KeyCode::Fn), None);
        // The game's key table (f_00404c10, at 0x535124, scan code + 0x100 if extended) gives F1
        // (0x53515f = table + 0x3b) its key 1 and right Alt (0x53525c = table + 0x138) its key
        // 0x15: the same scan codes as here.
        assert_eq!(0x535124 + 0x3b, 0x53515f);
        let alt = windows_key(KeyCode::AltRight).unwrap();
        assert_eq!(0x535124 + alt.scan + 0x100 * alt.extended as u32, 0x53525c);
        // No two keys share a scan code.
        let all: Vec<WinKey> = ALL.iter().filter_map(|&c| windows_key(c)).collect();
        let mut codes: Vec<u32> = all.iter().map(|k| k.scan | (k.extended as u32) << 8).collect();
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
    }

    #[test]
    fn lparams() {
        let a = windows_key(KeyCode::KeyA).unwrap();
        assert_eq!(key_lparam(a, false, false, false), 0x001e_0001); // pressed
        assert_eq!(key_lparam(a, false, true, false), 0x401e_0001); // held, repeating
        assert_eq!(key_lparam(a, false, true, true), 0xc01e_0001); // released
        let up = windows_key(KeyCode::ArrowUp).unwrap();
        assert_eq!(key_lparam(up, true, false, false), 0x2148_0001); // extended, Alt held
        assert_eq!(key_by_name("enter"), Some(KeyCode::Enter));
        assert_eq!(key_by_name("N"), Some(KeyCode::KeyN));
        assert_eq!(key_by_name("nonsense"), None);
    }

    const ALL: [KeyCode; 104] = {
        use KeyCode::*;
        [
            Escape, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0, Minus, Equal,
            Backspace, Tab, KeyQ, KeyW, KeyE, KeyR, KeyT, KeyY, KeyU, KeyI, KeyO, KeyP, BracketLeft, BracketRight,
            Enter, ControlLeft, KeyA, KeyS, KeyD, KeyF, KeyG, KeyH, KeyJ, KeyK, KeyL, Semicolon, Quote, Backquote,
            ShiftLeft, Backslash, KeyZ, KeyX, KeyC, KeyV, KeyB, KeyN, KeyM, Comma, Period, Slash, ShiftRight,
            NumpadMultiply, AltLeft, Space, CapsLock, F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, NumLock, ScrollLock,
            Numpad7, Numpad8, Numpad9, NumpadSubtract, Numpad4, Numpad5, Numpad6, NumpadAdd, Numpad1, Numpad2,
            Numpad3, Numpad0, NumpadDecimal, IntlBackslash, F11, F12, NumpadEnter, ControlRight, NumpadDivide,
            PrintScreen, AltRight, Home, ArrowUp, PageUp, ArrowLeft, ArrowRight, End, ArrowDown, PageDown, Insert,
            Delete, SuperLeft, SuperRight, ContextMenu,
        ]
    };
}
