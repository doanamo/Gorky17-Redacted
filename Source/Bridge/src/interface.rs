//! The interface over the location: its sprites, tooltips, the cursor's text, keys.

use bridge_macros::game_function;
use crate::{TextBuffer, Var};
use crate::sprites::SpriteSet;
use crate::heroes::Hero;
use crate::items::Item;

/// The cursor's sprite set, mouse.spr (`load_interface_sprites` loads it; None before).
pub const MOUSE_SPRITES: Var<Option<SpriteSet>> = Var::at(0x0065_1b4c);

/// The health bar's sprite set (`cursor_text_draw`: frame 0 the bar, frame 1 its red fill, drawn
/// one pixel right, as wide as itself less one times the health's share; None before loaded).
pub const HEALTH_BAR_SPRITES: Var<Option<SpriteSet>> = Var::at(0x0064_fd20);

/// The text the tooltip and the cursor's text draw (`item_tooltip_set` writes an item's).
pub const TOOLTIP_TEXT: TextBuffer = TextBuffer::at(0x0065_1b50, 0x100);

/// Draws a unit's info beside the mouse (x + 40, at least 70 wide, kept left of x 638: fixed, the 640 screen), after the panel: its health "%d/%d" in font 3 at the mouse's y, the health bar at +12, TOOLTIP_TEXT (its name) in font 2 at +20, then from +35 its known armour class and immunities as icons, 17 apart, three to a row (the first row's first place is the armour's); with no unit only the text.
#[game_function(0x0045_5d90, stdcall, sure, hook = replace)]
pub fn cursor_text_draw(unit: Option<crate::battle::Unit>);

/// Loads the interface's fonts and sprite sets, among them mouse.spr (the cursor, MOUSE_SPRITES).
#[game_function(0x0045_a190, untyped, guess)]
pub fn load_interface_sprites();

/// Per-frame key handling: Space flips the interface panel's shown flag (PANEL_SHOWN) unless game_state_blocks_save, also keys 0x0e and 0x63.
#[game_function(0x0045_a870, untyped, guess)]
pub fn game_keys_update();

/// Draws TOOLTIP_TEXT at the mouse, white, font 2, kept on screen; replaced (item_tooltip.rs: second row).
#[game_function(0x0045_bef0, cdecl, sure, hook = replace)]
pub fn tooltip_draw();

/// Writes an item's tooltip into the buffer: healing item (kind 0x14) "Name +N HP", weapon with a level "Name Lv.N", else the name; replaced (item_tooltip.rs).
#[game_function(0x0045_c6b0, cdecl, sure, hook = replace)]
pub fn item_tooltip_set(item: Option<Item>, hero: Option<Hero>);
