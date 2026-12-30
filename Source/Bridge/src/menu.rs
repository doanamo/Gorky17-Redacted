//! The menu screen (screen 3): the main menu and its drawing, the load and save slots, saving and loading games.

use bridge_macros::{game_function, game_struct};
use crate::canvas::Surface;
use crate::machine::{rd32, wr8, wr32};
use crate::value::fixed;
use crate::{Caller, GameStr, Var};

/// A menu screen's menu (the main menu, the load and save menus, ...).
#[game_struct]
pub struct Menu {
    /// The first item shown.
    #[at(0x14)]
    first_shown: i32,
    /// How many items it has.
    #[at(0x18)]
    count: i32,
    /// The item selected.
    #[at(0x1c)]
    selected: i32,
    /// How far its title and rows are moved down, for drawing, shadows and clicks alike (rows start at the setting MENU_START_Y, 220; a row's
    /// height in the submenus, which have a title, and two in the menus under the options, whose title has a free row above it).
    #[at(0x20)]
    down: i32,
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
pub struct MenuItem {
    /// Set when it can be selected (the up and down keys skip the others).
    #[at(0x4)]
    selectable: bool,
}

/// The class of a menu item with text only (the base of the others).
const ITEM_CLASS: u32 = 0x0050_84f4;
/// The class of a button: text and a callback.
const BUTTON_CLASS: u32 = 0x0050_84c4;
/// The class of a load or save slot (0x7c bytes): +0x70 1 in the load menu, +0x74 the slot's number.
const SLOT_CLASS: u32 = 0x0050_8464;

impl Menu {
    /// Adds `item` as its first item (menu_add puts it last; the items shown keep array order).
    pub fn insert_first(self, item: MenuItem) {
        menu_add(self, item);
        let (Some(items), count) = (self.items().get(), self.count().get()) else { return };
        for i in (1..count.max(0) as u32).rev() {
            items.item(i).set(items.item(i - 1).get());
        }
        items.item(0).set(Some(item));
    }
    /// Runs `f` with its first item taken out (the items after it one place up; the count, the
    /// selection and the first row shown one less), then puts it back: a selection or first row
    /// `f` changed is moved down one again, otherwise they are as they were.
    pub fn without_first(self, f: impl FnOnce()) {
        let (Some(items), count) = (self.items().get(), self.count().get()) else { return f() };
        if count <= 0 {
            return f();
        }
        let first = items.item(0).get();
        let (selected, first_shown) = (self.selected().get(), self.first_shown().get());
        for i in 1..count as u32 {
            items.item(i - 1).set(items.item(i).get());
        }
        let (set_selected, set_first) = ((selected - 1).max(0), (first_shown - 1).max(0));
        self.count().set(count - 1);
        self.selected().set(set_selected);
        self.first_shown().set(set_first);
        f();
        for i in (1..count as u32).rev() {
            items.item(i).set(items.item(i - 1).get());
        }
        items.item(0).set(first);
        self.count().set(count);
        let back = |now: i32, set: i32, kept: i32| if now != set { now + 1 } else { kept };
        self.selected().set(back(self.selected().get(), set_selected, selected));
        self.first_shown().set(back(self.first_shown().get(), set_first, first_shown));
    }
}

impl MenuItem {
    /// A new item of `size` bytes from the game's heap with its text (copied by item_set_text),
    /// as the game's inlined constructors make one: the text item's class, shown, no text yet.
    fn new(size: u32, text: GameStr) -> Option<MenuItem> {
        let item = MenuItem(crate::crt::allocate(size)?);
        let at = item.0.get();
        wr32(at, ITEM_CLASS);
        wr8(at + 4, 1);
        item_set_text(item, text);
        Some(item)
    }
    /// A button with `text` whose click calls `function` (cdecl, one argument), as the main
    /// menu's own.
    pub fn new_button(text: GameStr, function: u32) -> Option<MenuItem> {
        let item = MenuItem::new(0x14, text)?;
        wr32(item.0.get(), BUTTON_CLASS);
        item_set_callback(item, function, 0);
        Some(item)
    }
    /// A slot of the load menu (`load`) or the save menu for save number `slot`, as
    /// build_main_menu makes its 30.
    pub fn new_slot(text: GameStr, slot: u32, load: bool) -> Option<MenuItem> {
        let item = MenuItem::new(0x7c, text)?;
        let at = item.0.get();
        wr32(at, SLOT_CLASS);
        wr32(at + 0x70, load as u32);
        wr32(at + 0x74, slot);
        Some(item)
    }
    /// The save number, when it is a load or save slot.
    pub fn save_slot(self) -> Option<u32> {
        let at = self.0.get();
        (rd32(at) == SLOT_CLASS).then(|| rd32(at + 0x74))
    }
    /// True when its software drawing method (vtable +0x20, which menu_draw_software calls per
    /// item shown through f_00413160) only returns: `ret 4`, or `mov eax, value; ret 4` (the main
    /// menu's item, 0x414900, returns 1). Only the load and save slots draw there.
    pub fn draws_nothing_in_software(self) -> bool {
        use crate::machine::rd8;
        let at = rd32(rd32(self.0.get()) + 0x20);
        let ret4 = |a: u32| [rd8(a), rd8(a + 1), rd8(a + 2)] == [0xc2, 0x04, 0x00];
        ret4(at) || (rd8(at) == 0xb8 && ret4(at + 5))
    }
}

/// How far apart the menus' rows are, in pixels.
pub const MENU_ROW_PITCH: Var<i32> = Var::at(0x0056_e074);
/// The current menu (menu_draw_software's `this`).
pub const CURRENT_MENU: Var<Option<Menu>> = Var::at(0x0056_dde0);
/// The menu screen's root menu (build_main_menu makes it and the others).
pub const ROOT_MENU: Var<Option<Menu>> = Var::at(0x0056_e204);
/// The save menu (its slots).
pub const SAVE_MENU: Var<Option<Menu>> = Var::at(0x0056_e208);
/// The load menu (its slots).
pub const LOAD_MENU: Var<Option<Menu>> = Var::at(0x0056_e20c);
/// All its menus: the root, save, load and options menus and the two under the options.
pub const MENUS: [Var<Option<Menu>>; 6] = [ROOT_MENU, SAVE_MENU, LOAD_MENU, Var::at(0x0056_e210), Var::at(0x0056_e214), Var::at(0x0056_e218)];
/// The screen captured on entering the menu (capture_menu_thumbnail): the picture a save writes.
pub const MENU_THUMBNAIL: Surface = Surface(fixed(0x0054_c880));
/// Its pixels: the screen's middle 640 columns shrunk to 213×160 (every third pixel), RGB 565, rows of 426 bytes.
pub const MENU_THUMBNAIL_PIXELS: u32 = 0x0055_d3a0;
/// The hovered save's picture (the load and save menus) and its pixels, the same size; capture_menu_thumbnail sets it up too.
pub const SLOT_THUMBNAIL: Surface = Surface(fixed(0x0054_c7a0));
pub const SLOT_THUMBNAIL_PIXELS: u32 = 0x0054_c960;
/// The screen's pixel format (a DDPIXELFORMAT) the thumbnails are made with.
pub const SCREEN_FORMAT: u32 = 0x0054_b098;

/// draw_main_menu's call of set_view_frustum for the background (its return address).
pub const BACKGROUND_VIEW: Caller = Caller(0x0041_661f);
/// How far the menu's shadows fall from their text or sprite: (point - mouse) times this / 256 (menu_shadow_offset).
pub const MENU_SHADOW_STRENGTH: Var<i32> = Var::at(0x0056_de4c);
/// The most the menu's shadows move, either way on each axis (menu_shadow_offset).
pub const MENU_SHADOW_LIMIT: Var<i32> = Var::at(0x0056_e044);
/// draw_main_menu's call of menu_shadow_offset for the logo's shadow.
pub const LOGO_SHADOW: Caller = Caller(0x0041_6583);
/// draw_main_menu's calls of draw_sprite for the logo's glow, the logo (Direct3D only, with its jitter) and the logo (both renderers), all at x 10.
pub const LOGO_SPRITES: [Caller; 3] = [Caller(0x0041_6542), Caller(0x0041_65d5), Caller(0x0041_66da)];
/// Its calls of draw_sprite for the two lenses, at x 640 - mouse - size / 2.
pub const LENS_SPRITES: [Caller; 2] = [Caller(0x0041_6874), Caller(0x0041_6915)];
/// slot_draw_picture's calls with x first on the stack: the frame (draw_sprite_frame, two) and the picture (blit_surface_rect, two: the screen's or the hovered save's).
pub const SLOT_PICTURE_CALLS: [Caller; 4] = [Caller(0x0041_52f9), Caller(0x0041_536e), Caller(0x0041_5326), Caller(0x0041_5352)];

/// Releases the two thumbnail surfaces (0x54c880, the screen captured on entering the menu, and 0x54c7a0, the one loaded for the hovered slot); the menu's teardown calls it.
#[game_function(0x0041_29e0, cdecl, guess)]
pub fn release_menu_thumbnail();

/// Appends an item to a menu (count +0x18, the item array +0x28 and its end +0x2c).
#[game_function(0x0041_2dc0, thiscall, sure)]
pub fn menu_add(this: Menu, item: MenuItem);

/// Refreshes the load/save menu (this = menu): finds the newest save (item i = file i+1), selects it and scrolls to it; hooked (quick_save.rs) to run without our quick slot.
#[game_function(0x0041_2f70, thiscall, sure, hook = replace)]
pub fn menu_refresh(this: Menu);

/// The main menu's "new game": plays introkon.asf, new_game_start, change_location to the start, then menu_to_game.
#[game_function(0x0041_3380, untyped, sure)]
pub fn menu_new_game();

/// Entering the menu in a running game: shrinks the screen into a 213x160 buffer (0x55d3a0) and wraps it as the surface 0x54c880, the picture a save writes; hooked (save_info.rs).
#[game_function(0x0041_33c0, cdecl, sure, hook = replace)]
pub fn capture_menu_thumbnail();

/// Builds the menu screen's root menu (0x56e204) and its submenus (load 0x56e20c, save 0x56e208, options 0x56e210); items: text, callback or submenu.
#[game_function(0x0041_34e0, cdecl, sure, hook = replace)]
pub fn build_main_menu();

/// Sets a menu item's text (a copy).
#[game_function(0x0041_4740, thiscall, sure)]
pub fn item_set_text(this: MenuItem, text: GameStr);

/// Sets a button's callback (cdecl, one argument) and a text for it (0: none).
#[game_function(0x0041_4a30, thiscall, sure)]
pub fn item_set_callback(this: MenuItem, function: u32, text: u32);

/// A load/save slot's +0x20: the picture's frame (draw_sprite_frame at 407, 5) and the screen's or the hovered save's picture (blit_surface_rect, 213x160 at 412, 10).
#[game_function(0x0041_52d0, untyped, guess)]
pub fn slot_draw_picture();

/// A save slot widget's save (thiscall): save_game(slot's path, the widget's text), the picture SaveGame\<slot>.bmp from 0x54c880, then closes the menu; quick_save.rs repeats it without closing.
#[game_function(0x0041_5830, untyped, sure)]
pub fn save_slot_save();

/// Marks the menu's item above, past those not shown, round to the last (the up key), with the sound "menu1".
#[game_function(0x0041_5940, untyped, sure)]
pub fn menu_select_previous();

/// Marks the menu's item below, past those not shown, round to the first (the down key), with the sound "menu1".
#[game_function(0x0041_59d0, untyped, sure)]
pub fn menu_select_next();

/// One tick of the menu screen (screen_update's case 3): the mouse and keys against the current menu's items.
#[game_function(0x0041_5ad0, cdecl, sure, hook = replace)]
pub fn main_menu_update();

/// Leaves the menu for the game: f_00415de0, then screen_request(1); the end of menu_new_game (used by --level, console.rs).
#[game_function(0x0041_6100, cdecl, guess)]
pub fn menu_to_game();

/// draw_main_menu's pass in the locked picture: each item's +0x20 (the load and save slots' picture and text).
#[game_function(0x0041_6110, cdecl, guess, hook = replace)]
pub fn menu_draw_software();

/// draw_main_menu's pass over the current menu (f_00413070): each item's +0xc, the text in the menu font at x 320.
#[game_function(0x0041_6200, cdecl, guess, hook = replace)]
pub fn menu_draw_items();

/// Draws the current menu's title in the menu font centred on x 320, then f_004130c0 (each item's +0x10 and +0x18).
#[game_function(0x0041_6220, cdecl, guess, hook = replace)]
pub fn menu_draw_title();

/// Moves a point (pointers to x, y) away from the mouse: by (point - mouse) * 0x56de4c / 256, clamped to 0x56e044; the menu's shadows.
#[game_function(0x0041_6270, cdecl, sure, hook = replace)]
pub fn menu_shadow_offset(x: Var<i32>, y: Var<i32>);

/// Draws the current menu's visible items' shadows (each item's +0x14, at y 0x56e05c in steps of 0x56e074).
#[game_function(0x0041_62e0, cdecl, sure, hook = replace)]
pub fn menu_draw_shadows();

/// Draws a frame of the main menu: the lens flare (MenuFlare, white_circle, lens, lens2 .3df) and the panels.
#[game_function(0x0041_6330, untyped, sure)]
pub fn draw_main_menu();

/// True while something forbids saving (0x68b154 set, or the current mode object is one of three at 0x651ad0, 0x64ef40, 0x64fdc0); the Escape menu's save item needs it false.
#[game_function(0x0045_bf90, cdecl, guess)]
pub fn game_state_blocks_save() -> bool;

/// Writes a save: (path, name) to SaveGame\<n>.sav and its .dat; hooked (save_info.rs).
#[game_function(0x0047_2020, cdecl, sure, hook = replace)]
pub fn save_game(path: GameStr, name: GameStr);

/// Loads the save at the path (the load slot's click, continue_game.rs, quick_save.rs); fades and changes location. It rebuilds every location of the save before it returns, compiling each object's script again (script_preprocess_file); hooked (stun_guns.rs).
#[game_function(0x0047_2400, cdecl, sure, hook = replace)]
pub fn load_game(path: GameStr);
