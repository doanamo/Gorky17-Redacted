//! quick_save.rs: a "quick" save slot (slot 31) with keys: F5 / Cmd+S saves, F9 / Cmd+L loads
//! (a deliberate addition to the original, Phase 4; the user asked for it).
//!
//! **No new save logic:** the slot is a 31st widget in the game's own load and save menus (the
//! original builds 30 in a loop in `build_main_menu`, `f_004134e0`: a 0x7c-byte object, vtable
//! 0x508464, slot number at +0x74, "load menu" flag at +0x70, text at +8; `continue_game.rs` hooks
//! the builder and calls `add_slots` at its end). The keys do what a click on that slot does:
//!
//! * **Save** is the slot widget's save routine (`f_00415830`, thiscall on the widget) without
//!   the part that closes the menu: `f_00472020(path of "<slot>", the widget's text)` writes the
//!   save, then the save's picture (`SaveGame\<slot>.bmp`) is written from the screen surface
//!   0x54c880 through the game's file object (`f_004032c0`, `f_004033c0(path, 'c', 0)`,
//!   `f_0042c220(file, surface)`, `f_004035c0`, `f_00403350`). Allowed exactly where the
//!   Escape menu offers "save": a game running (0x592840), `[0x696ea0] == 0` and
//!   `f_0045bf90()` false (`build_main_menu`, 0x4138a4).
//! * **Load** is the load slot's click (`continue_game::load_slot`).
//!
//! **The toast** (top left, "quick saved" and so on) is drawn with the main menu's own text routine
//! (`f_0047b160`: this = a font object, the menu's (0x56dde8, only while the menu is up) or one of our own made the same way; args x, y (floats, the text is
//! centred on x), text, scale, colour 0x00GGGGGG, a flag). The menu blends its text additively, so
//! the fade is the grey going down to black. Drawn from `tooltip_draw` (`f_0045bef0`, every frame
//! of the game screen), before the tooltip.
//!
//! The keys come from `window.rs` (real keys) and `user32.rs` (scripted keys) through `key`, which
//! swallows them; the request is carried out in the game thread at the start of the next frame's
//! key handling (`f_004201d0`, hooked: ours first, then the original).

use crate::call_guest;
use std::sync::Mutex;
use crate::cpu::{Cpu, rd32, wr8, wr32, write_bytes};
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use winit::keyboard::KeyCode;

/// The quick slot's number: after the original's 30.
pub const SLOT: u32 = 31;
const TEXT: &[u8] = b"quick save\0";

const ROOT_MENU_SAVE: u32 = 0x0056_e208;
const ROOT_MENU_LOAD: u32 = 0x0056_e20c;
const GAME_RUNNING: u32 = 0x0059_2840;
const SAVE_BLOCKED: u32 = 0x0069_6ea0;
const SCREEN_SURFACE: u32 = 0x0054_c880;
/// The menu's entry captures the screen into SCREEN_SURFACE (213x160); leaving the menu releases it.
const CAPTURE_SCREEN: u32 = 0x0041_33c0;
const RELEASE_CAPTURE: u32 = 0x0041_29e0;

const MALLOC: u32 = 0x0040_2950;
const SPRINTF: u32 = 0x004f_7355;
const SAVE_PATH: u32 = 0x0044_a910;
const SAVE_GAME: u32 = 0x0047_2020;
const NOT_SAVEABLE: u32 = 0x0045_bf90;
const ITEM_SET_TEXT: u32 = 0x0041_4740;
const MENU_ADD: u32 = 0x0041_2dc0;
const FILE_NEW: u32 = 0x0040_32c0;
const FILE_OPEN: u32 = 0x0040_33c0;
const FILE_WRITE_BMP: u32 = 0x0042_c220;
const FILE_CLOSE: u32 = 0x0040_35c0;
const FILE_DROP: u32 = 0x0040_3350;
const VTABLE_ITEM: u32 = 0x0050_84f4;
const VTABLE_SLOT: u32 = 0x0050_8464;
const FMT_D: u32 = 0x0051_c948;
const PLAY_SOUND: u32 = 0x0043_27f0;
const SND_KEYACCEPT: u32 = 0x0051_dbf0;
const SND_DATA: u32 = 0x0069_71f8;
const ONE: u32 = 0x3f80_0000;

const FONT_NEW: u32 = 0x0047_ad40;
const FONT_NAME: u32 = 0x0051_db34;
const DRAW_MENU_TEXT: u32 = 0x0047_b160;
const TEXT_WIDTH: u32 = 0x0047_ab90;
const PUSH_BLEND: u32 = 0x0040_8a90;
const SET_BLEND: u32 = 0x0040_8ad0;
const POP_BLEND: u32 = 0x0040_8ab0;
/// 0x53d0c8: the current screen (1 = the game, 3 = the menu).
const SCREEN: u32 = 0x0053_d0c8;
const GAME_SCREEN: u32 = 1;

/// The toast: where it is, how big, how long it stays at full brightness and how long it fades (ms).
const TOAST_X: f32 = 14.0;
const TOAST_Y: f32 = 24.0;
const TOAST_SCALE: f32 = 0.5;
const TOAST_HOLD: u32 = 1500;
const TOAST_FADE: u32 = 1000;
/// The text and the tick it started.
static TOAST: Mutex<Option<(String, u32)>> = Mutex::new(None);

fn toast(text: &str) {
    *TOAST.lock().unwrap() = Some((text.to_string(), crate::state().clock.ticks()));
}

/// Our own copy of the menu's font (the menu's is only there while the menu is), made the way
/// `build_main_menu` makes it: `malloc(0x1418)`, then `f_0047ad40(name 0x51db34, 256, 256, -6)`.
fn font(c: &mut Cpu) -> u32 {
    static FONT: AtomicU32 = AtomicU32::new(0);
    let font = FONT.load(Ordering::Relaxed);
    if font != 0 {
        return font;
    }
    let object = call_guest(c, MALLOC, &[0x1418]);
    c.ecx = object;
    call_guest(c, FONT_NEW, &[FONT_NAME, 0x100, 0x100, -6i32 as u32]);
    FONT.store(object, Ordering::Relaxed);
    object
}

/// Draws the toast, if one is showing (hook on `tooltip_draw`, before the tooltip).
pub fn draw_toast(c: &mut Cpu) {
    let mut guard = TOAST.lock().unwrap();
    let Some((text, start)) = guard.clone() else { return };
    let age = crate::state().clock.ticks().wrapping_sub(start);
    if age >= TOAST_HOLD + TOAST_FADE {
        *guard = None;
        return;
    }
    drop(guard);
    let font = font(c);
    let level = if age < TOAST_HOLD { 1.0 } else { 1.0 - (age - TOAST_HOLD) as f32 / TOAST_FADE as f32 };
    let grey = (level * 255.0) as u32;
    let colour = grey << 16 | grey << 8 | grey;
    let saved = c.esp;
    c.esp -= 0x100;
    let buf = c.esp + 0x20;
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    write_bytes(buf, &bytes);
    c.ecx = font;
    call_guest(c, TEXT_WIDTH, &[buf]);
    let width = c.fpu.st[c.fpu.top as usize & 7] as f32;
    c.fpu.full &= !(1u32 << c.fpu.top);
    c.fpu.top = (c.fpu.top + 1) & 7;
    let x: f32 = TOAST_X + width * TOAST_SCALE / 2.0;
    call_guest(c, PUSH_BLEND, &[]);
    call_guest(c, SET_BLEND, &[1]);
    c.ecx = font;
    call_guest(c, DRAW_MENU_TEXT, &[x.to_bits(), TOAST_Y.to_bits(), buf, TOAST_SCALE.to_bits(), colour, 0]);
    call_guest(c, POP_BLEND, &[]);
    c.esp = saved;
}

const NONE: u8 = 0;
const SAVE: u8 = 1;
const LOAD: u8 = 2;
/// The request the keys made, waiting for the game thread.
static REQUEST: AtomicU8 = AtomicU8::new(NONE);

/// A key event of the window or of a script: true when it is one of ours (F5, F9, Cmd+S,
/// Cmd+L) and so not for the game. The release of F5 and F9 is swallowed as well.
pub fn key(code: KeyCode, pressed: bool, repeat: bool, cmd: bool) -> bool {
    let request = match code {
        KeyCode::F5 => SAVE,
        KeyCode::F9 => LOAD,
        KeyCode::KeyS if cmd => SAVE,
        KeyCode::KeyL if cmd => LOAD,
        _ => return false,
    };
    if pressed && !repeat {
        REQUEST.store(request, Ordering::Relaxed);
    }
    true
}

/// Called at the end of the menu builder: adds the quick slot to the load and save menus, as
/// their first item (always in view in the scrolling list).
pub fn add_slots(c: &mut Cpu) {
    for (menu_var, load) in [(ROOT_MENU_LOAD, 1), (ROOT_MENU_SAVE, 0)] {
        let saved = c.esp;
        let text = c.esp - 0x40;
        c.esp = text;
        write_bytes(text, TEXT);
        let item = call_guest(c, MALLOC, &[0x7c]);
        wr32(item, VTABLE_ITEM);
        wr8(item + 4, 1);
        wr32(item + 8, 0);
        c.ecx = item;
        call_guest(c, ITEM_SET_TEXT, &[text]);
        wr32(item, VTABLE_SLOT);
        wr32(item + 0x74, SLOT);
        wr8(item + 0x78, 0);
        wr32(item + 0x70, load);
        wr8(item + 0x79, 0);
        let menu = rd32(menu_var);
        c.ecx = menu;
        call_guest(c, MENU_ADD, &[item]);
        c.esp = saved;
        // It went last; move it to the front (the array at +0x28, the count at +0x18).
        let array = rd32(menu + 0x28);
        let count = rd32(menu + 0x18);
        for i in (1..count).rev() {
            wr32(array + 4 * i, rd32(array + 4 * (i - 1)));
        }
        wr32(array, item);
    }
}

static REFRESHING: AtomicU8 = AtomicU8::new(0);

/// Hook on `f_00412f70` (replace; thiscall, this = a menu): the load/save menu's refresh looks for
/// the newest save by array position (item i = file i+1), selects it and scrolls to it. With our
/// slot first every index is one off, and the quick save (file 31) lands at the last index, which
/// scrolled the list to the bottom. So the original runs without our slot (it is taken out of the
/// array for the call, with the "back" item after the slots), and the selection it made is shifted by one when the slot is put back.
pub fn refresh_menu(c: &mut Cpu) -> bool {
    let menu = c.ecx;
    if (menu != rd32(ROOT_MENU_LOAD) && menu != rd32(ROOT_MENU_SAVE))
        || REFRESHING.swap(1, Ordering::Relaxed) != 0
    {
        return false;
    }
    let array = rd32(menu + 0x28);
    let count = rd32(menu + 0x18);
    let ours = count > 0 && rd32(rd32(array)) == VTABLE_SLOT && rd32(rd32(array) + 0x74) == SLOT;
    if !ours {
        REFRESHING.store(0, Ordering::Relaxed);
        return false;
    }
    let item = rd32(array);
    let selected = rd32(menu + 0x1c);
    for i in 1..count {
        wr32(array + 4 * (i - 1), rd32(array + 4 * i));
    }
    // Only the original's 30 slots are looked at: file 31 would be the "back" item's.
    wr32(menu + 0x18, (count - 1).min(30));
    c.ecx = menu;
    call_guest(c, 0x0041_2f70, &[]);
    for i in (1..count).rev() {
        wr32(array + 4 * i, rd32(array + 4 * (i - 1)));
    }
    wr32(array, item);
    wr32(menu + 0x18, count);
    // The original selects the newest save (index 0 stays selected when there is none); our slot
    // is index 0, so a selection it made moves down one.
    let now = rd32(menu + 0x1c);
    let index = if now != selected { now + 1 } else { now };
    wr32(menu + 0x1c, index);
    // It scrolls so the newest save is the first row. If that save is in view from the top anyway
    // (or there is no save at all), start at the top so our slot shows too.
    let list = rd32(0x0056_dde0);
    if index < rd32(list + 0x38) {
        wr32(list + 0x14, 0);
    }
    REFRESHING.store(0, Ordering::Relaxed);
    c.esp += 4;
    true
}

/// Where the Escape menu offers "save".
fn can_save(c: &mut Cpu) -> bool {
    rd32(GAME_RUNNING) != 0 && rd32(SAVE_BLOCKED) == 0 && call_guest(c, NOT_SAVEABLE, &[]) & 0xff == 0
}

/// Writes the save and its picture into the quick slot (the slot widget's save, `f_00415830`,
/// without closing the menu).
fn save(c: &mut Cpu, text: u32) {
    let saved = c.esp;
    call_guest(c, CAPTURE_SCREEN, &[]);
    let file = saved - 0xc0; // the game's file object (0x44 bytes)
    let buf = saved - 0x40;
    c.esp = file;
    call_guest(c, SPRINTF, &[buf, FMT_D, SLOT]);
    let path = call_guest(c, SAVE_PATH, &[9, buf]);
    call_guest(c, SAVE_GAME, &[path, text]);
    c.ecx = file;
    call_guest(c, FILE_NEW, &[]);
    let bmp = call_guest(c, SAVE_PATH, &[10, buf]);
    c.ecx = file;
    call_guest(c, FILE_OPEN, &[bmp, 0x63, 0]);
    if rd32(file + 0x20) == 0 {
        call_guest(c, FILE_WRITE_BMP, &[file, SCREEN_SURFACE]);
    }
    c.ecx = file;
    call_guest(c, FILE_CLOSE, &[]);
    c.ecx = file;
    call_guest(c, FILE_DROP, &[]);
    c.esp = saved;
    call_guest(c, RELEASE_CAPTURE, &[]);
}

/// Hook on `f_004201d0` (the per-frame debug keys): carries out a request, then lets the
/// original run (returns false).
pub fn frame(c: &mut Cpu) -> bool {
    let request = REQUEST.swap(NONE, Ordering::Relaxed);
    if request == NONE {
        return false;
    }
    let in_game = rd32(GAME_RUNNING) != 0 && rd32(SCREEN) == GAME_SCREEN;
    if request == SAVE {
        if in_game && can_save(c) {
            let saved = c.esp;
            let text = c.esp - 0x20;
            c.esp = text;
            write_bytes(text, TEXT);
            save(c, text);
            c.esp = saved;
            call_guest(c, PLAY_SOUND, &[SND_KEYACCEPT, SND_DATA, ONE]);
            eprintln!("gorky17: quick save: slot {SLOT}");
            toast("quick saved");
        } else {
            eprintln!("gorky17: quick save: not possible here");
            toast("cannot save here");
        }
    } else if in_game && crate::continue_game::slot_exists(SLOT) {
        eprintln!("gorky17: quick load: slot {SLOT}");
        crate::continue_game::load_slot(c, SLOT, false);
        toast("quick loaded");
    } else {
        eprintln!("gorky17: quick load: nothing to load here");
        toast(if in_game { "no quick save yet" } else { "cannot load here" });
    }
    false
}
