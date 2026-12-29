//! The player's heroes.

use bridge_macros::{game_function, game_struct, vtable};
use crate::{GameStr, Var};
use crate::characters::Character;
use crate::items::Item;
use crate::world::WorldObject;
use crate::sprites::{Rect, SpriteSet};
use crate::value::fixed;

/// A hero (one of the player's characters).
#[game_struct]
pub struct Hero {
    /// Its id (the party is sorted by it; the leader has the lowest).
    #[at(0x58)]
    id: u32,
    /// Non-zero once it is marked deleted (DELETEOBJECT); the location's tick removes it.
    #[at(0x60)]
    deleted: u32,
    /// Non-zero while a cutscene hides it ("away").
    #[at(0x3114)]
    away: u32,
    /// The item in its hand (the weapon).
    #[at(0x3250)]
    hand: Option<Item>,
    /// Its armour.
    #[at(0x3258)]
    armour: Option<Item>,
    /// The item list's scroll position it had (kept per hero).
    #[at(0x32c4)]
    item_list_scroll: i32,
    /// Its small portrait's sprite set (`draw_portrait`; None before it is loaded).
    #[at(0x24584)]
    portrait: Option<SpriteSet>,
    /// Experience waiting to be added (`hero_add_experience` adds it).
    #[at(0x245d4)]
    pending_experience: u32,
    /// The action points it has spent this turn: what its walks cost, all of them once it defends
    /// or when it can't act. `action_points` itself stays whole.
    #[at(0x2460c)]
    action_cost: f32,
    /// Non-zero once it has acted this turn (attacked, defended, pushed, used a healing item) or
    /// when it can't act; walking leaves it 0 (`hero_turn_reset` clears it). The inventory
    /// screen marks such a hero's portrait.
    #[at(0x24610)]
    turn_record: u32,
    /// Its weapon list: its level and landed hits with each weapon it has hit with, `weapon_skill_count`
    /// of them (room for 50).
    #[at(0x24644, stride = 12)]
    weapon_skill: [WeaponSkill],
    /// How many entries its weapon list has.
    #[at(0x2489c)]
    weapon_skill_count: i32,
    /// Points at its action points for a turn (`action_cost` holds those spent).
    #[at(0x248b0)]
    action_points: Option<Var<i32>>,
    /// Points at its experience.
    #[at(0x248c8)]
    experience: Option<Var<u32>>,
    /// Points at its level (0-19).
    #[at(0x248cc)]
    level: Option<Var<u32>>,
    /// Points at its party flag: 0 in the party, 1 not (yet, or any more); scripts set it
    /// (`HERO_EnableEnumerate`, `SETHERO`), then `party_refresh` rebuilds the party.
    #[at(0x24a40)]
    party_flag: Option<Var<u32>>,
}

/// One entry of a hero's weapon list (`Hero::weapon_skill`).
#[game_struct]
pub struct WeaponSkill {
    /// The weapon's item id.
    #[at(0x0)]
    item_id: u32,
    /// The hero's level with it (1 when the entry is made).
    #[at(0x4)]
    level: i32,
    /// The hits it has landed with it, counted from the entry's start and never reset
    /// (`hero_weapon_hit`).
    #[at(0x8)]
    hits: i32,
}

/// The party: the heroes the player has now, in order (`party_refresh` rebuilds it).
#[game_struct]
pub struct Party {
    /// The heroes, `count` of them.
    #[at(0x0)]
    hero: [Option<Hero>],
    /// How many heroes there are.
    #[at(0x18)]
    count: u32,
}

/// The game's one party.
pub const PARTY: Party = Party(fixed(0x006b_4e78));

#[vtable]
impl Hero {
    /// The hero's name, the one items record as their owner (vtable +0x18); None for null (a
    /// hero half torn down or not fully loaded).
    #[slot(0x18)]
    pub fn name(self) -> Option<GameStr>;
}

impl Hero {
    /// Whether the hero's name is `name` (any case); false for a hero without one.
    pub fn is_named(self, name: &[u8]) -> bool {
        self.name().is_some_and(|n| n.eq_ignore_ascii_case(name))
    }
    /// The hero's name for a log line ("(no name)" for none).
    pub fn name_text(self) -> String {
        self.name().map_or_else(|| "(no name)".into(), GameStr::to_string_lossy)
    }
    /// The hero as a world object.
    pub fn object(self) -> WorldObject {
        WorldObject(self.0)
    }
    /// The hero as a character (its screen rectangle, place and states).
    pub fn character(self) -> Character {
        Character(self.0)
    }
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
#[game_function(0x0042_b300, thiscall, guess)]
pub fn hero_update_held(this: Hero);

/// Makes a hero the active one (ACTIVE_HERO; refused for 0, for a hero out of the fight and in some states): its name in the panel, in a battle unit_select with the camera's glide, then panel_hero_changed (0x45ad05, its only caller) and a sound; the clicks on a hero and on a portrait call it, and the game itself (defending, a counter-attack, ...). Replaced (battle_replay: the player's clicks, HERO_CLICK_SELECT and PORTRAIT_CLICK_SELECT, told from the game's own choices).
#[game_function(0x0045_acb0, cdecl, sure, hook = replace)]
pub fn set_active_hero(hero: Hero);

/// Draws a hero portrait sprite in a rectangle; state 2 normal, 3 greyed; hooked (portrait.rs) so every hero out of moves is greyed.
#[game_function(0x0047_d6e0, cdecl, guess, hook = replace)]
pub fn draw_portrait(rect: Option<Rect>, sprite: Option<SpriteSet>, state: u32);

/// The state of `draw_portrait` for a portrait as it is.
pub const PORTRAIT_NORMAL: u32 = 2;
/// The state of `draw_portrait` for a greyed portrait.
pub const PORTRAIT_GREYED: u32 = 3;

/// Rebuilds the party (PARTY) from the heroes whose party flag is 0, sorted by id, keeps or picks the active hero; hooked (party.rs: items of a hero who left go to the leader).
#[game_function(0x0048_1ce0, cdecl, sure, hook = replace)]
pub fn party_refresh();

/// True if the item (by id) is in the hero's list in table 0x5270a0 (heroes 29 and 24; Uzi, Shotgun and other weapons, not Medusa's attacks); its callers skip a held-weapon step when true.
#[game_function(0x0048_1f50, cdecl, guess)]
pub fn hero_weapon_listed(hero_id: u32, item_id: u32) -> bool;

/// The experience a level (0-19) needs, from a table; 0 otherwise.
#[game_function(0x0048_f9c0, thiscall, sure)]
pub fn hero_level_experience(this: Hero, level: u32) -> u32;

/// Thiscall on a hero: adds the pending experience (+0x245d4) to the experience ([+0x248c8]), raises the level ([+0x248cc]) while it exceeds hero_level_experience, 5 points a level; then the level-up screen: stats_popup_open at 250,40 as the mode with the points.
#[game_function(0x0048_fa30, thiscall, sure)]
pub fn hero_add_experience(this: Hero);

/// The hero's level with an item (by its item id) from its weapon list; 1 if not in it, 10 for a fighter that is not a hero.
#[game_function(0x0048_fdb0, thiscall, sure)]
pub fn item_level_for_hero(this: Hero, id: u32) -> i32;

/// Thiscall on a hero, (item id, level): sets its level with the weapon, its weapon list entry made (level 1, no hits) when missing; the heroes' set-up calls it for their starting weapons, and so does a script command's handler (0x4be9db).
#[game_function(0x0048_fe30, thiscall, sure)]
pub fn hero_set_weapon_level(this: Hero, item_id: u32, level: i32);

/// Thiscall on a hero, (item id, unused: weapon_hit passes 7): a hit landed with the weapon: its weapon list entry (made at level 1 when missing) counts one more hit, and level n goes up when the hits reach entry n of the int table at 0x528c8c (0, 2, 4, 6, 9, 12, 15, 19, 23, 28, then 1,000,000: level 10 is the cap); 1 when it went up (weapon_hit then shows a message), 0 otherwise and for a fighter that is not a hero; hooked (weapon_levels.rs: levels past 10).
#[game_function(0x0048_fea0, thiscall, sure, hook = replace)]
pub fn hero_weapon_hit(this: Hero, item_id: u32, unused: u32) -> u32;

/// Thiscall on the target hero, (item, user): heals by the item's value, plus ceil(value × 0.15) when the user's id is 0x18 (MacFadden), capped at the maximum, or clears a state for the special items (0x413-0x419; GAS_ANTIDOTE poisoned, without healing); does nothing when the item's value is 0, which the gas antidote's script sets; always 1; hooked (gas_antidote.rs).
#[game_function(0x0048_ff50, thiscall, sure, hook = replace)]
pub fn hero_apply_healing_item(this: Hero, item: Item, user: u32) -> u32;

/// Starts a state when the fighter's resistance (f_004caa80, by the script's pr* order: 1 fire, 5 freeze, 6 tranquilizer, 7 gas, 8 flammability) and its armour let it: 1 burning (+0x248dc, 3 turns), 2 frozen (+0x248e0, 2; +0x3264 = 100), 3 poisoned (+0x248e4, 3), 4 flammable (+0x248ec), 5 +0x248f0, 6 tranquilized (+0x248f4, 2), 8 poisoned (+0x248e8); one turn more in the enemies' turn (ENEMY_TURN_RUNNING); the weapon's effect_time is not read; 1 when started; hooked (stun_turns.rs: one-turn stuns, and the stuns an enemy then resists, stun_resistance.rs; burning on a flammable fighter whatever its immunity, flammable_fire.rs).
#[game_function(0x0049_00f0, thiscall, sure, hook = replace)]
pub fn fighter_start_state(this: Character, kind: u32, attacker: u32) -> u32;

/// fighter_start_state's kind for burning (an igniting hit on a flammable fighter, fire weapons).
pub const STATE_BURNING: u32 = 1;
/// fighter_start_state's kind for frozen (a liquid nitrogen hit).
pub const STATE_FROZEN: u32 = 2;
/// fighter_start_state's kind for tranquilized (darts, stun grenades, the stun gun).
pub const STATE_TRANQUILIZED: u32 = 6;

/// Stores the hero class's vtable 0x50a244 in an object (35 bytes; a constructor's tail).
#[game_function(0x0049_2340, untyped, guess)]
pub fn hero_object_init();
