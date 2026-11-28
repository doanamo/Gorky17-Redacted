//! The menu screen (screen 3): the main menu and its drawing, the load and save slots, saving and loading games.

use bridge_macros::{game_function, game_struct};
use crate::Var;

/// A menu screen's menu (the main menu, the load and save menus, ...).
#[game_struct]
pub struct Menu {
    /// The first item shown.
    #[at(0x14)]
    first_shown: i32,
    /// How many items it has.
    #[at(0x18)]
    count: i32,
    /// Its items (`count` of them).
    #[at(0x28)]
    items: Option<MenuItems>,
    /// How many items it shows from `first_shown` on.
    #[at(0x38)]
    shown: i32,
}

/// A menu's items.
#[game_struct]
pub struct MenuItems {
    #[at(0x0)]
    item: [Option<MenuItem>],
}

/// An item of a menu (a button, a load or save slot).
#[game_struct]
pub struct MenuItem {}

impl MenuItem {
    /// True when its software drawing method (vtable +0x20, which menu_draw_software calls per
    /// item shown through f_00413160) only returns: `ret 4`, or `mov eax, value; ret 4` (the main
    /// menu's item, 0x414900, returns 1). Only the load and save slots draw there.
    pub fn draws_nothing_in_software(self) -> bool {
        use crate::machine::{rd32, rd8};
        let at = rd32(rd32(self.0.get()) + 0x20);
        let ret4 = |a: u32| [rd8(a), rd8(a + 1), rd8(a + 2)] == [0xc2, 0x04, 0x00];
        ret4(at) || (rd8(at) == 0xb8 && ret4(at + 5))
    }
}

/// The current menu (menu_draw_software's `this`).
pub const CURRENT_MENU: Var<Option<Menu>> = Var::at(0x0056_dde0);

/// Releases the two thumbnail surfaces (0x54c880, the screen captured on entering the menu, and 0x54c7a0, the one loaded for the hovered slot); the menu's teardown calls it.
#[game_function(0x0041_29e0, untyped, guess)]
pub fn release_menu_thumbnail();

/// Refreshes the load/save menu (this = menu): finds the newest save (item i = file i+1), selects it and scrolls to it; hooked (quick_save.rs) to run without our quick slot.
#[game_function(0x0041_2f70, untyped, sure)]
pub fn menu_refresh();

/// The main menu's "new game": plays introkon.asf, new_game_start, change_location to the start, then menu_to_game.
#[game_function(0x0041_3380, untyped, sure)]
pub fn menu_new_game();

/// Entering the menu in a running game: shrinks the screen into a 213x160 buffer (0x55d3a0) and wraps it as the surface 0x54c880, the picture a save writes.
#[game_function(0x0041_33c0, untyped, sure)]
pub fn capture_menu_thumbnail();

/// Builds the menu screen's root menu (0x56e204) and its submenus (load 0x56e20c, save 0x56e208, options 0x56e210); items: text, callback or submenu.
#[game_function(0x0041_34e0, untyped, sure)]
pub fn build_main_menu();

/// A load/save slot's +0x20: the picture's frame (draw_sprite_frame at 407, 5) and the screen's or the hovered save's picture (blit_surface_rect, 213x160 at 412, 10).
#[game_function(0x0041_52d0, untyped, guess)]
pub fn slot_draw_picture();

/// A save slot widget's save (thiscall): save_game(slot's path, the widget's text), the picture SaveGame\<slot>.bmp from 0x54c880, then closes the menu; quick_save.rs repeats it without closing.
#[game_function(0x0041_5830, untyped, sure)]
pub fn save_slot_save();

/// One tick of the menu screen (screen_update's case 3): the mouse and keys against the current menu's items.
#[game_function(0x0041_5ad0, untyped, sure)]
pub fn main_menu_update();

/// Leaves the menu for the game: f_00415de0, then screen_request(1); the end of menu_new_game (used by --level, console.rs).
#[game_function(0x0041_6100, untyped, guess)]
pub fn menu_to_game();

/// draw_main_menu's pass in the locked picture: each item's +0x20 (the load and save slots' picture and text).
#[game_function(0x0041_6110, untyped, guess)]
pub fn menu_draw_software();

/// draw_main_menu's pass over the current menu (f_00413070): each item's +0xc, the text in the menu font at x 320.
#[game_function(0x0041_6200, untyped, guess)]
pub fn menu_draw_items();

/// Draws the current menu's title in the menu font centred on x 320, then f_004130c0 (each item's +0x10 and +0x18).
#[game_function(0x0041_6220, untyped, guess)]
pub fn menu_draw_title();

/// Moves a point (pointers to x, y) away from the mouse: by (point - mouse) * 0x56de4c / 256, clamped to 0x56e044; the menu's shadows.
#[game_function(0x0041_6270, untyped, sure)]
pub fn menu_shadow_offset();

/// Draws the current menu's visible items' shadows (each item's +0x14, at y 0x56e05c in steps of 0x56e074).
#[game_function(0x0041_62e0, untyped, sure)]
pub fn menu_draw_shadows();

/// Draws a frame of the main menu: the lens flare (MenuFlare, white_circle, lens, lens2 .3df) and the panels.
#[game_function(0x0041_6330, untyped, sure)]
pub fn draw_main_menu();

/// True while something forbids saving (0x68b154 set, or the current mode object is one of three at 0x651ad0, 0x64ef40, 0x64fdc0); the Escape menu's save item needs it false.
#[game_function(0x0045_bf90, untyped, guess)]
pub fn game_state_blocks_save();

/// Writes a save: (path, name) to SaveGame\<n>.sav and its .dat.
#[game_function(0x0047_2020, untyped, sure)]
pub fn save_game();

/// Loads the save at the path (the load slot's click, continue_game.rs, quick_save.rs); fades and changes location.
#[game_function(0x0047_2400, untyped, sure)]
pub fn load_game();
