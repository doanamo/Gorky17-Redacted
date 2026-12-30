//! continue_game.rs: a "continue" item at the top of the main menu that loads the newest save.
//!
//! **The original's menu** (`build_main_menu`, `f_004134e0`, built each time the menu screen is
//! entered, torn down by `menu_to_game`, `f_00416100`): one root menu whose items are objects with
//! a class, a text and, for a plain button, a callback (`item_set_callback`). `menu_add` appends
//! an item; the items are laid out in array order. "Resume" exists only in a running game.
//! A click on a save slot of the load menu (`f_00415470`, activate) does: `sprintf(buf, "%d",
//! slot)`, check the file opens (`f_0044a910(9, buf)` is its path, `fopen`/`fclose`), fade
//! (`f_004200b0`), `f_00472400(path)` loads, `f_00416100()` leaves the menu.
//!
//! **Here** `build_main_menu` is hooked: the original builds the menu, then in the main menu
//! (no game running) with at least one save we add a button before "new game". Its callback is a
//! placeholder address of ours (like a Windows function): when clicked it picks the newest
//! numbered slot (`SaveGame\1.sav`-`30.sav` by last-write time, as the game's own search for the
//! newest, `f_00412f70`; `battle.sav` is not a slot) and does what a click on that slot does.
//!
//! Every menu is centred between the logo and our labels at the bottom (version_label.rs): one of `FULL_ROWS` rows (the Escape menu, the
//! load and save menus) is `UP` pixels higher than the original's, where its last row would touch the labels, and a shorter one has the
//! same middle. A comparison picture of the original's look, which has no labels, has them in their place.

use bridge::crt::{fclose, fopen};
use bridge::fades::{FADE_LEVEL, fade_to};
use bridge::menu::{CURRENT_MENU, LOAD_MENU, MENU_ROW_PITCH, MENUS, MenuItem, ROOT_MENU, SAVE_MENU, build_main_menu, load_game, menu_to_game};
use bridge::program::{CURRENT_LEVEL, CURRENT_SCREEN, SCREEN_MENU, game_file_path};
use bridge::sound::{INTERFACE_SOUND_PLACE, KEY_ACCEPT_SOUND, sound_slot_play};
use bridge::{Flow, with_game_str};
use std::time::SystemTime;

/// The load menu's slots.
const SLOTS: u32 = crate::game::menus::quick_save::SLOT;
/// The callback's name for the placeholder address (dispatched by `platform::call`).
pub const CALLBACK: &str = "GORKY17!continue_game";
/// The button's text, in the style of the menu's others.
const TEXT: &[u8] = b"continue";
/// `game_file_path`'s kind for a save (`SaveGame\<name>.sav`).
pub const SAVE_PATH: u32 = 9;
/// The load slot's fade in from black: 0.05 a tick.
const FADE_STEP: f32 = -0.05;
/// How far a menu of `FULL_ROWS` rows is moved up, in pixels.
const UP: i32 = 32;
/// The rows of the longest menus, a submenu's title included.
const FULL_ROWS: i32 = 6;
/// How far each of `MENUS` was moved up (down, when negative).
static MOVED_UP: std::sync::Mutex<[i32; MENUS.len()]> = std::sync::Mutex::new([0; MENUS.len()]);

/// The newest numbered save slot (1-30), by last-write time; None without saves.
pub fn newest_slot() -> Option<u32> {
    let mut best: Option<(u32, SystemTime)> = None;
    for (save, stored) in save_file::list(crate::state().files.saves_folder()) {
        let Some(n) = save.parse::<u32>().ok().filter(|n| (1..=SLOTS).contains(n)) else { continue };
        let Ok(time) = stored.written() else { continue };
        // Strictly newer, like the game's CompareFileTime == 1: the lowest slot wins a tie.
        if best.is_none_or(|(b, t)| time > t || (time == t && n < b)) {
            best = Some((n, time));
        }
    }
    best.map(|(n, _)| n)
}

/// Hook on `build_main_menu`: lets the original build the menu, then adds our button.
pub fn build_menu() -> Flow {
    build_main_menu::original();
    crate::game::menus::quick_save::add_slots();
    if crate::state().continue_entry && CURRENT_LEVEL.get().is_none() {
        if let Some(slot) = newest_slot() {
            add_button();
            eprintln!("gorky17: main menu: continue button added (newest save: slot {slot})");
        }
    }
    centre_menus();
    Flow::Done(())
}

/// Moves each menu to the middle of the room between the logo and our labels, by how many rows it shows.
fn centre_menus() {
    let pitch = MENU_ROW_PITCH.get();
    for (menu, moved_up) in MENUS.iter().zip(MOVED_UP.lock().unwrap().iter_mut()) {
        let Some(menu) = menu.get() else { continue };
        let down = menu.down().get();
        // A submenu's title is in the row above its items; the menus under the options leave another one free above it.
        let title = i32::from(down > 0);
        let rows = menu.count().get().min(menu.shown().get()) + title;
        *moved_up = UP + (down - title * pitch) - (FULL_ROWS - rows).max(0) * pitch / 2;
        menu.down().set(down - *moved_up);
    }
}

/// The button last added (the menu is built anew each time it is entered).
static BUTTON: std::sync::Mutex<Option<MenuItem>> = std::sync::Mutex::new(None);

/// Adds the button as the first item of the root menu.
fn add_button() {
    let callback = crate::platform::kernel32::placeholder(CALLBACK);
    let (Some(item), Some(menu)) = (with_game_str(TEXT, |text| MenuItem::new_button(text, callback)), ROOT_MENU.get()) else { return };
    menu.insert_first(item);
    *BUTTON.lock().unwrap() = Some(item);
}

/// Runs `draw` with the menu shown without the items we add first (this button, the quick save
/// slot of the load and save menus), then puts them back: for a drawing in the original's look.
pub fn as_original(draw: impl FnOnce()) {
    let Some(menu) = CURRENT_MENU.get().filter(|_| CURRENT_SCREEN.get() == SCREEN_MENU) else { return draw() };
    let first = menu.items().get().filter(|_| menu.count().get() > 0).and_then(|items| items.item(0).get());
    let ours = first.is_some_and(|item| {
        (Some(menu) == ROOT_MENU.get() && Some(item) == *BUTTON.lock().unwrap())
            || ((Some(menu) == LOAD_MENU.get() || Some(menu) == SAVE_MENU.get()) && item.save_slot() == Some(crate::game::menus::quick_save::SLOT))
    });
    let moved = crate::render::original_look::drawing_shot();
    let down = menu.down().get();
    if moved {
        let index = MENUS.iter().position(|m| m.get() == Some(menu));
        menu.down().set(down + index.map_or(0, |i| MOVED_UP.lock().unwrap()[i]));
    }
    if ours { menu.without_first(draw) } else { draw() }
    if moved {
        menu.down().set(down);
    }
}

/// Whether the slot's save file exists (as the load menu checks: it opens).
pub fn slot_exists(slot: u32) -> bool {
    save_exists(&slot.to_string())
}

/// Whether the save `SaveGame\<name>.sav` exists (its archive, or the game's loose files).
pub fn save_exists(name: &str) -> bool {
    crate::state().files.save(name).is_some()
}

/// Does what a click on the slot in the load menu does (`f_00415470`): sound, fade, load, and
/// (`leave_menu`, from a menu) leave the menu.
pub fn load_slot(slot: u32, leave_menu: bool) {
    load_save(&slot.to_string(), leave_menu);
}

/// The same for the save `SaveGame\<name>.sav` (a battle replay's start, battle_replay).
pub fn load_save(save: &str, leave_menu: bool) {
    with_game_str(save.as_bytes(), |name| {
        let file = with_game_str(b"rb", |mode| fopen(game_file_path(SAVE_PATH, name), mode));
        if file == 0 {
            return;
        }
        sound_slot_play(KEY_ACCEPT_SOUND, INTERFACE_SOUND_PLACE, 1.0);
        fclose(file);
        FADE_LEVEL.set(1.0);
        fade_to(0.0, FADE_STEP);
        eprintln!("gorky17: loading save {save}");
        load_game(game_file_path(SAVE_PATH, name));
        if leave_menu {
            menu_to_game();
        }
    });
}

/// The button was clicked (its callback, through `platform::call`): loads the newest save.
pub fn clicked() {
    if let Some(slot) = newest_slot() {
        load_slot(slot, true);
    }
}
