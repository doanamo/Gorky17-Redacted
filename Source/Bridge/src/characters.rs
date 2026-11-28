//! Characters (heroes, enemies, obstacles): making and drawing them.

use bridge_macros::game_function;
use crate::heroes::Hero;

/// Makes a .act object (object_load): class 0x50868c, drawn by character_draw; reads update, angle, rotSpeed (animated scenery).
#[game_function(0x0042_1cf0, untyped, guess)]
pub fn actor_create();

/// Draws the weapon in a character's hands as a model of its own (object_draw from 0x429768); called by character_draw_model (0x42a1ba) after the body.
#[game_function(0x0042_94f0, untyped, guess)]
pub fn character_draw_weapon();

/// Draws a character's model (thiscall): world transform from x, y, z through the pointers at +0x2456c/+0x24570/+0x24574 and the angle through +0x2457c (plus offsets +0x31f4..+0x3200), then the model and its attachments; characters.rs blends those values between ticks.
#[game_function(0x0042_a080, untyped, sure)]
pub fn character_draw_model();

/// A character's 3D drawing (vtable +0x50 of the character classes 0x50a244, 0x50868c; location_frame calls it per object): effects by state (+0x3120), then character_draw_model; draws nothing while the death fade counter +0x311c is below 255.
#[game_function(0x0042_a2e0, untyped, sure)]
pub fn character_draw();

/// A character's translucent drawing in the late pass (called first by character_status_draw): state 6 (+0x3120) fades by +0x3260; else a dead fighter's fade-out while +0x311c is 1-254 (blend mode 2, alpha +0x311c / 255), through character_draw_model.
#[game_function(0x0042_a620, untyped, guess)]
pub fn character_draw_fading();

/// A character's screen rectangle (vtable +0x5c, called per object only by the location's tick at 0x4202e2): projects the model (set_model_transform, then 0x44c210) and its four attachments into the screen rectangle and the nearest depth (Hero's screen_ fields); selection_brackets.rs calls it again when drawing.
#[game_function(0x0042_a930, thiscall, sure)]
pub fn character_screen_rect(this: Hero);

/// Makes a hero or fighter (.hro, .ftr; object_load) by its script's classType (0-0x12): classes 0x50d290-0x50de58 (14, 0xe8 apart) and 0x50e028.
#[game_function(0x004b_c6c0, untyped, guess)]
pub fn character_create();

/// Makes a .obs object (object_load): class 0x50e1f8, drawn by character_draw: the breakable crates (04em_wcrate1..6, kind 1017).
#[game_function(0x004b_d780, untyped, guess)]
pub fn obstacle_create();

/// Makes a .obs_i object (object_load): class 0x50e2e0, drawn by character_draw.
#[game_function(0x004b_d830, untyped, guess)]
pub fn obstacle_i_create();

/// A character's status over it (vtable +0x54 of the character classes): character_draw_fading first (location_frame's late pass, which leaves 0x592868 unset), then the "Flame" sprite when +0x248dc and +0x3130 are set, then the label (string.tab 526-530: +0x248f4 stunned, +0x248e4 and +0x248e8 poisoned, +0x248ec flammable, +0x248fc enraged) in the 3d_msg font at half scale, additive (blend mode 1).
#[game_function(0x004d_c700, untyped, sure)]
pub fn character_status_draw();
