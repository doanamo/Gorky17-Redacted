//! quick_save.rs: a "quick" save slot (slot 31) with keys: F5 / Cmd+S saves, F9 / Cmd+L loads
//! (a deliberate addition to the original).
//!
//! **No new save logic:** the slot is a 31st widget in the game's own load and save menus (the
//! original builds 30 in a loop in `build_main_menu`, `f_004134e0`; `MenuItem::new_slot` makes
//! one the same way; `continue_game.rs` hooks the builder and calls `add_slots` at its end). The
//! keys do what a click on that slot does:
//!
//! * **Save** is the slot widget's save routine (`f_00415830`, thiscall on the widget) without
//!   the part that closes the menu: `save_game(path of "<slot>", the widget's text)` writes the
//!   save, then the save's picture (`SaveGame\<slot>.bmp`) is written from the screen captured on
//!   entering the menu through the game's file object (`canvas::with_game_file`, opened with
//!   mode 'c', `write_surface_bmp`). Allowed exactly where the Escape menu offers "save": a game
//!   running, no battle and `game_state_blocks_save()` false (`build_main_menu`).
//! * **Load** is the load slot's click (`continue_game::load_slot`).
//!
//! **The toast** (top left, "quick saved" and so on, in the release's language from `text_localization.txt`
//! like the slot's name) is drawn with the main menu's own text routine
//! (`draw_menu_text`, `f_0047b160`, on a font object: the menu's exists only while the menu is up,
//! so we make our own the same way; x, y with the text centred on x, text, scale, colour
//! 0x00GGGGGG, a flag). The menu blends its text additively, so the fade is the grey going down to
//! black. Drawn from `tooltip_draw` (`f_0045bef0`, every frame of the game screen), before the
//! tooltip. Some screens (the inventory) call it with the render target locked: there a
//! Direct3D toast waits for the unlock, as the renderer's unlock paints every pixel the game
//! wrote since the lock over the picture (render/renderer.rs), the toast's place among them
//! (the lock reads the picture back with the toast, then the game draws the screen over it).
//!
//! The keys come from `window.rs` (real keys) and `user32.rs` (scripted keys) through `key`, which
//! swallows them; the request is carried out in the game thread at the start of the next frame's
//! key handling (`debug_keys_update`, `f_004201d0`, hooked: ours first, then the original).

use bridge::battle::BATTLE_RUNNING;
use bridge::canvas::{MENU_FONT_NAME, MenuFont, draw_menu_text, game_file_close, game_file_open, menu_font_new, menu_text_width, with_game_file, write_surface_bmp};
use bridge::menu::{
    CURRENT_MENU, LOAD_MENU, MENU_THUMBNAIL, Menu, MenuItem, SAVE_MENU, capture_menu_thumbnail, game_state_blocks_save, menu_refresh, release_menu_thumbnail,
    save_game,
};
use bridge::program::{CURRENT_SCREEN, CURRENT_LEVEL, SCREEN_LOCATION, game_file_path};
use bridge::renderer::{BLEND_ADD, pop_blend_mode, push_blend_mode, set_blend_mode};
use bridge::sound::{INTERFACE_SOUND_PLACE, KEY_ACCEPT_SOUND, sound_slot_play};
use bridge::{Flow, GameStr, with_game_str};
use crate::game::texts;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;
use winit::keyboard::KeyCode;

/// The quick slot's number: after the original's 30.
pub const SLOT: u32 = 31;
/// `game_file_path`'s kind for a save's picture (`SaveGame\<name>.bmp`).
const PICTURE_PATH: u32 = 10;
/// `game_file_open`'s mode that creates the file.
const CREATE: u32 = b'c' as u32;

/// The toast: where it is, how big, how long it stays at full brightness and how long it fades (ms).
const TOAST_X: f32 = 14.0;
const TOAST_Y: f32 = 24.0;
const TOAST_SCALE: f32 = 0.5;
const TOAST_HOLD: u32 = 1500;
const TOAST_FADE: u32 = 1000;
/// The text (in the game's code page), when it started (`Clock::now`, which, unlike
/// `GetTickCount`'s reading, leaves the deterministic clock where it is) and whether it keeps to
/// the 640 frame (`look_toast`).
static TOAST: Mutex<Option<(Vec<u8>, Duration, bool)>> = Mutex::new(None);

/// Shows the text of `key` (text_localization.txt) at the frame's top left.
pub fn toast(key: &str) {
    show(key, false);
}

/// Shows the text of `key` at the 640 frame's top left, in a wide frame too: F1's message, which
/// both looks draw while they fade into each other (render/original_look.rs). The original's
/// picture shows in the wide frame's middle 640: at the wide frame's own top left, the two
/// pictures' messages stood half the extra width apart, and every switch jumped between them.
pub fn look_toast(key: &str) {
    show(key, true);
}

fn show(key: &str, narrow: bool) {
    let state = crate::state();
    *TOAST.lock().unwrap() = Some((state.texts.get(key).to_vec(), state.clock.now(), narrow));
}

/// Our own copy of the menu's font (the menu's is only there while the menu is), made the way
/// `build_main_menu` makes it. Also for version_label.rs.
pub fn font() -> Option<MenuFont> {
    static FONT: Mutex<Option<MenuFont>> = Mutex::new(None);
    if let Some(font) = *FONT.lock().unwrap() {
        return Some(font);
    }
    let font = MenuFont::allocate()?;
    menu_font_new(font, MENU_FONT_NAME, 0x100, 0x100, -6);
    *FONT.lock().unwrap() = Some(font);
    Some(font)
}

/// A toast drawn with Direct3D while the render target was locked, to draw after the unlock.
static AFTER_UNLOCK: AtomicBool = AtomicBool::new(false);

/// Draws the toast, if one is showing (hook on `tooltip_draw`, before the tooltip); not into an
/// F2 or F3 screenshot of the original's look (render/original_look.rs), though into the window and the
/// fade in it. With Direct3D and the render target locked, after the unlock (`unlocked`).
pub fn draw_toast() {
    if crate::render::original_look::drawing_shot() {
        return;
    }
    if !bridge::software::drawing_with_software() && bridge::software::target_locked() {
        AFTER_UNLOCK.store(true, Ordering::Relaxed);
        return;
    }
    draw_now();
}

/// Hook on `unlock_render_target`: the unlock, then a toast `draw_toast` held back for it.
pub fn unlocked() -> Flow {
    bridge::renderer::unlock_render_target::original();
    if AFTER_UNLOCK.swap(false, Ordering::Relaxed) {
        draw_toast();
    }
    Flow::Done(())
}

fn draw_now() {
    let Some((text, start, narrow)) = TOAST.lock().unwrap().clone() else { return };
    let age = u32::try_from(crate::state().clock.now().saturating_sub(start).as_millis()).unwrap_or(u32::MAX);
    if age >= TOAST_HOLD + TOAST_FADE {
        *TOAST.lock().unwrap() = None;
        return;
    }
    let Some(font) = font() else { return };
    let level = if age < TOAST_HOLD { 1.0 } else { 1.0 - (age - TOAST_HOLD) as f32 / TOAST_FADE as f32 };
    let grey = (level * 255.0) as u32;
    let colour = grey << 16 | grey << 8 | grey;
    with_game_str(&text, |text| {
        let width = menu_text_width(font, text) as f32;
        // The frame's extra width is 0 in the original's look and in its picture drawn alongside.
        let inset = if narrow { (crate::game::widescreen::frame_extra() / 2) as f32 } else { 0.0 };
        let x: f32 = inset + TOAST_X + width * TOAST_SCALE / 2.0;
        push_blend_mode();
        set_blend_mode(BLEND_ADD);
        // The window in the original's look draws with the Software Renderer, and some screens
        // call `tooltip_draw` with the render target unlocked (the inventory).
        bridge::software::with_target_locked(|| draw_menu_text(font, x, TOAST_Y, text, TOAST_SCALE, colour, 0));
        pop_blend_mode();
    });
}

const NONE: u8 = 0;
const SAVE: u8 = 1;
const LOAD: u8 = 2;
/// The request the keys made, waiting for the game thread.
static REQUEST: AtomicU8 = AtomicU8::new(NONE);

/// The quick slot and its keys are on (the setting `quick-save`, main.rs); off, the load and save
/// menus have the original's 30 slots and the keys go to the game.
pub static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A key event of the window or of a script: true when it is one of ours (F5, F9, Cmd+S,
/// Cmd+L) and so not for the game. The release of F5 and F9 is swallowed as well.
pub fn key(code: KeyCode, pressed: bool, repeat: bool, cmd: bool) -> bool {
    if !ENABLED.load(Ordering::Relaxed) {
        return false;
    }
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
pub fn add_slots() {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    for (menu, load) in [(LOAD_MENU, true), (SAVE_MENU, false)] {
        let (Some(menu), Some(item)) = (menu.get(), with_game_str(crate::state().texts.get(texts::QUICK_SAVE), |text| MenuItem::new_slot(text, SLOT, load))) else { continue };
        menu.insert_first(item);
    }
}

/// Hook on `menu_refresh` (f_00412f70, on a menu): the load/save menu's refresh looks for the
/// newest save by array position (item i = file i+1), selects it and scrolls to it. With our slot
/// first every index is one off, and the quick save (file 31) lands at the last index, which
/// scrolled the list to the bottom. So the original runs without our slot (it is taken out of the
/// array for the call, with the "back" item after the slots), and the selection it made is
/// shifted by one when the slot is put back.
pub fn refresh_menu(menu: Menu) -> Flow {
    if !ENABLED.load(Ordering::Relaxed) || (Some(menu) != LOAD_MENU.get() && Some(menu) != SAVE_MENU.get()) {
        return Flow::RunOriginal;
    }
    let (Some(items), count) = (menu.items().get(), menu.count().get()) else { return Flow::RunOriginal };
    let first = items.item(0).get();
    if count <= 0 || first.and_then(|i| i.save_slot()) != Some(SLOT) {
        return Flow::RunOriginal;
    }
    let count = count as u32;
    let selected = menu.selected().get();
    for i in 1..count {
        items.item(i - 1).set(items.item(i).get());
    }
    // Only the original's 30 slots are looked at: file 31 would be the "back" item's.
    menu.count().set((count - 1).min(30) as i32);
    menu_refresh::original(menu);
    for i in (1..count).rev() {
        items.item(i).set(items.item(i - 1).get());
    }
    items.item(0).set(first);
    menu.count().set(count as i32);
    // The original selects the newest save (index 0 stays selected when there is none); our slot
    // is index 0, so a selection it made moves down one.
    let now = menu.selected().get();
    let index = if now != selected { now + 1 } else { now };
    menu.selected().set(index);
    // It scrolls so the newest save is the first row. If that save is in view from the top anyway
    // (or there is no save at all), start at the top so our slot shows too.
    if let Some(list) = CURRENT_MENU.get() {
        if index < list.shown().get() {
            list.first_shown().set(0);
        }
    }
    Flow::Done(())
}

/// Where the Escape menu offers "save".
pub fn can_save() -> bool {
    CURRENT_LEVEL.get().is_some() && BATTLE_RUNNING.get() == 0 && !game_state_blocks_save()
}

/// Writes the save and its picture into the quick slot (the slot widget's save, `f_00415830`,
/// without closing the menu).
fn save(text: GameStr) {
    capture_menu_thumbnail();
    with_game_str(SLOT.to_string().as_bytes(), |name| {
        save_game(game_file_path(crate::game::menus::continue_game::SAVE_PATH, name), text);
        with_game_file(|file| {
            game_file_open(file, game_file_path(PICTURE_PATH, name), CREATE, 0);
            if file.error().get() == 0 {
                write_surface_bmp(file, MENU_THUMBNAIL);
            }
            game_file_close(file);
        });
    });
    release_menu_thumbnail();
}

/// Hook on `debug_keys_update` (the per-frame debug keys): carries out a request, then lets the
/// original run.
pub fn frame() -> Flow {
    let request = REQUEST.swap(NONE, Ordering::Relaxed);
    if request == NONE {
        return Flow::RunOriginal;
    }
    let in_game = CURRENT_LEVEL.get().is_some() && CURRENT_SCREEN.get() == SCREEN_LOCATION;
    if request == SAVE {
        if in_game && can_save() {
            with_game_str(crate::state().texts.get(texts::QUICK_SAVE), save);
            sound_slot_play(KEY_ACCEPT_SOUND, INTERFACE_SOUND_PLACE, 1.0);
            eprintln!("gorky17: quick save: slot {SLOT}");
            toast(texts::QUICK_SAVED);
        } else {
            eprintln!("gorky17: quick save: not possible here");
            toast(texts::QUICK_CANNOT_SAVE);
        }
    } else if in_game && crate::game::menus::continue_game::slot_exists(SLOT) {
        eprintln!("gorky17: quick load: slot {SLOT}");
        crate::game::menus::continue_game::load_slot(SLOT, false);
        toast(texts::QUICK_LOADED);
    } else {
        eprintln!("gorky17: quick load: nothing to load here");
        toast(if in_game { texts::QUICK_NONE } else { texts::QUICK_CANNOT_LOAD });
    }
    Flow::RunOriginal
}
