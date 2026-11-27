//! The player's heroes.

use bridge_macros::{game_function, game_struct, vtable};
use crate::{GameStr, Var};

/// A hero (one of the player's characters).
#[game_struct]
pub struct Hero {}

#[vtable]
impl Hero {
    /// The hero's name, the one items record as their owner (vtable +0x18).
    #[slot(0x18)]
    pub fn name(self) -> GameStr;
}

/// The active hero: the one the player controls now.
pub const ACTIVE_HERO: Var<Option<Hero>> = Var::at(0x0065_1cb0);

/// The hero object with the given name (0 if the name is not a hero).
#[game_function(0x0042_b140, untyped, sure)]
pub fn find_hero();

/// Thiscall on a hero, (slot): 1 the hand (+0x3250), 2 the other slot (+0x324c), 3 both: clears the slot and the item's owner variable, then updates the held model.
#[game_function(0x0042_b250, untyped, sure)]
pub fn hero_unequip_slot();

/// Thiscall on a hero, (item): hero_unequip_slot for each slot holding that item.
#[game_function(0x0042_b2d0, untyped, sure)]
pub fn hero_unequip_item();

/// Updates what a hero holds after its equipped item (hero+0x3250) changed (item_list_update and the give call it on the hero).
#[game_function(0x0042_b300, untyped, guess)]
pub fn hero_update_held();

/// Makes a hero the active one (ACTIVE_HERO; refused for 0 and in some states), then calls panel_hero_changed (0x45ad05, its only caller).
#[game_function(0x0045_acb0, untyped, guess)]
pub fn set_active_hero();

/// Draws a hero portrait sprite in a rectangle; state 2 normal, 3 greyed (args: rect, sprite, state); hooked (portrait.rs) so the battle panel greys heroes out of attacks.
#[game_function(0x0047_d6e0, untyped, guess)]
pub fn draw_portrait();

/// Rebuilds the party array (0x6b4e78, count 0x6b4e90) from the heroes whose party flag is 0, sorted by id, keeps or picks the active hero; hooked (party.rs: items of a hero who left go to the leader).
#[game_function(0x0048_1ce0, untyped, sure)]
pub fn party_refresh();

/// True if the item (by id) is in the hero's list in table 0x5270a0 (heroes 29 and 24; Uzi, Shotgun and other weapons, not Medusa's attacks); its callers skip a held-weapon step when true.
#[game_function(0x0048_1f50, untyped, guess)]
pub fn hero_weapon_listed();

/// The experience a level (0-19) needs, from a table; 0 otherwise.
#[game_function(0x0048_f9c0, untyped, sure)]
pub fn hero_level_experience();

/// Thiscall on a hero: adds the pending experience (+0x245d4) to the experience ([+0x248c8]), raises the level ([+0x248cc]) while it exceeds hero_level_experience, 5 points a level; then the level-up screen: stats_popup_open at 250,40 as the mode with the points.
#[game_function(0x0048_fa30, untyped, sure)]
pub fn hero_add_experience();

/// The level of an item (by name id) for the hero in ecx; 0 if none.
#[game_function(0x0048_fdb0, untyped, guess)]
pub fn item_level_for_hero();

/// Thiscall on the target hero, (item, user): heals by the item's value (capped at the maximum) or clears a state for the special items (0x413-0x419); always 1.
#[game_function(0x0048_ff50, untyped, sure)]
pub fn hero_apply_healing_item();

/// Stores the hero class's vtable 0x50a244 in an object (35 bytes; a constructor's tail).
#[game_function(0x0049_2340, untyped, guess)]
pub fn hero_object_init();
