//! The battle panel's popups (weapon skills, character stats, item list) and its other functions.

use bridge_macros::game_function;

/// A scroll bar widget's position (this+0x34): the first item shown.
#[game_function(0x004a_e970, untyped, guess)]
pub fn scroll_widget_position();

/// A scroll bar widget's per-frame update (mouse on the track, handle drag, wheel and keys); used by the item list (this+0x28).
#[game_function(0x004a_ea50, untyped, guess)]
pub fn scroll_widget_update();

/// Opens the battle panel's weapon skills popup (thiscall on 0x6c5b58; x 5, y 0x28): it slides in from the left edge; battle_panel_update calls it for the pistol button, flag 0x6c6249.
#[game_function(0x004a_f020, untyped, sure)]
pub fn weapon_skills_open();

/// The weapon skills popup's per-frame update (slide, scroll bar, mouse; 2 when closed); replaced (popup_slide.rs: the slide on a timed curve; widescreen.rs: the frame's mouse in a wide frame).
#[game_function(0x004a_f110, untyped, sure)]
pub fn weapon_skills_update();

/// Draws the weapon skills popup (the hero's portrait and name, the weapons with their levels, a scroll bar); battle_panel_draw calls it first when 0x6c6249 is set.
#[game_function(0x004a_f450, untyped, sure)]
pub fn weapon_skills_draw();

/// Opens the battle panel's character stats popup (thiscall on 0x6c5fd0; x 450, y 60): it slides in from the right edge; battle_panel_update calls it for the chart button, flag 0x6c624a.
#[game_function(0x004a_f780, untyped, sure)]
pub fn stats_popup_open();

/// The character stats popup's per-frame update (slide, mouse; 2 when closed); replaced (popup_slide.rs: the slide on a timed curve; widescreen.rs: the frame's mouse in a wide frame).
#[game_function(0x004a_f890, untyped, sure)]
pub fn stats_popup_update();

/// Draws the character stats popup (portrait, name, level, experience, HP, walk range, luck, accuracy, counter attack, calmness bars); battle_panel_draw calls it when 0x6c624a is set.
#[game_function(0x004a_fe00, untyped, sure)]
pub fn stats_popup_draw();

/// Opens the item list panel (item_list.spr at 83,185; sorts the entries, sets the scroll bar); vtable 0x50b698 entry 0.
#[game_function(0x004b_0ed0, untyped, sure)]
pub fn item_list_open();

/// The item list's per-frame update: tooltip, a click uses or picks the item, right click closes, true when the mouse is over it; replaced (item_list.rs).
#[game_function(0x004b_0f90, untyped, sure)]
pub fn item_list_update();

/// Draws the item list: background, scroll bar, the items with their counts; replaced (item_list.rs).
#[game_function(0x004b_12f0, untyped, sure)]
pub fn item_list_draw();

/// Fills the item list with the items the active hero owns (stacks counted), then orders them (usable weapons first, ...).
#[game_function(0x004b_1510, untyped, guess)]
pub fn item_list_fill_and_sort();

/// Clears the battle panel's popup flags: item list 0x6c6248, weapon skills 0x6c6249, stats 0x6c624a; called at the panel's init (0x4b1ac5).
#[game_function(0x004b_1a90, untyped, sure)]
pub fn panel_close_popups();

/// Draws the battle panel: open popups (item list), portraits with HP bars, the pressed button, the weapon in hand with its ammo (frame 0x2c) and charges (item vtable 0xd0 has charges, 0xd8 how many; frames 0x2d/0x2e).
#[game_function(0x004b_1d50, untyped, sure)]
pub fn battle_panel_draw();

/// Cdecl (hero): the battle panel after a hero change: closes the item list (0x4b2c3a), reopens an open stats or weapon skills popup for a new hero, f_004b2ca0(1), last hero 0x6c6028; replaced (panel_hero.rs: the list stays open).
#[game_function(0x004b_2c30, untyped, sure)]
pub fn panel_hero_changed();
