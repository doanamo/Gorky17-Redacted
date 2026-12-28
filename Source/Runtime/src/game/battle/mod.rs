//! The battle interface: aiming (no attack on empty ground) and its damage preview, units' info as cards beside them (the targets' during an attack), the enemies' turn (their moves at the same time, their aim at flammable heroes), its deaths, their health, their attacks' damage and double blows, the heroes' flame and Ion Rifle beam from the gun, the battle panel's portraits and item list,
//! the hidden HUD's return, Space hiding the whole interface, the frozen state in the label over a character, smoother, faster turning.

pub mod aim;
pub mod aim_ahead;
pub mod attack_camera;
pub mod critical_hit_camera;
pub mod attack_cards;
pub mod attack_focus;
pub mod attack_preview;
pub mod bare_screen;
pub mod death_wait;
pub mod double_hit;
pub mod empty_attack;
pub mod enemy_ai;
pub mod enemy_damage;
pub mod enemy_health;
pub mod enemy_moves;
pub mod enemy_turn;
pub mod fire_combo;
pub mod flammable_fire;
pub mod grandma_turn;
pub mod group_camera;
pub mod gun_falloff;
pub mod gun_height;
pub mod incubus_blast;
pub mod panel_hero;
pub mod portrait;
pub mod unit_cards;
pub mod weapon_levels;
pub mod hud_restore;
pub mod immunity_messages;
pub mod status_label;
pub mod stun_gun_recharge;
pub mod stun_resistance;
pub mod stun_turns;
pub mod turn_speed;
pub mod uzi_burst;
