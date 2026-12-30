//! Sound: sound objects (Miles), positional sounds, music and speech.

use bridge_macros::{game_function, game_struct};
use crate::{GameStr, Var};
use crate::world::Point;

/// The x sound_place_volume_pan adds to the camera's x for the screen's centre (320.0, a double;
/// read by it only).
pub const SOUND_CENTRE_X: Var<f64> = Var::at(0x0050_8a30);
/// Sound settings it reads (floats): the distance from the centre heard at full volume (320) and
/// the pan's dead zone around the centre (320).
pub const SOUND_NEAR: Var<f32> = Var::at(0x0063_bd0c);
pub const SOUND_DEAD_ZONE: Var<f32> = Var::at(0x0063_bcdc);

/// The sound of picking an item in the item list, "Itemchoose".
pub const ITEM_CHOOSE_SOUND: GameStr = GameStr(crate::value::fixed(0x0051_f5f4));
/// The menu's sound of a choice taken, "keyaccept".
pub const KEY_ACCEPT_SOUND: GameStr = GameStr(crate::value::fixed(0x0051_dbf0));
/// The inventory's sound of its tabs' weapons button, "invbuttonweapons"; the count dialog's Accept
/// and Cancel play it too.
pub const INVENTORY_BUTTON_SOUND: GameStr = GameStr(crate::value::fixed(0x0051_f610));
/// The count dialog's sound of its - and + buttons, "invselect".
pub const INVENTORY_SELECT_SOUND: GameStr = GameStr(crate::value::fixed(0x0052_4acc));
/// The battle's sound of an attack refused, "battle_noammo": `attack_start` plays it (at
/// INTERFACE_SOUND_PLACE, volume 1) for a tile out of the weapon's reach or a weapon without ammo.
pub const NO_AMMO_SOUND: GameStr = GameStr(crate::value::fixed(0x0052_6d7c));
/// Where the interface's sounds play (three floats: x, y, z; the item list passes it).
pub const INTERFACE_SOUND_PLACE: Var<f32> = Var::at(0x0069_71f8);
/// Sets the music player object's speech volume (+4, 0-100, clamped): the registry's `vvolume`; play_speech scales it to Miles' 0-127.
#[game_function(0x0040_ebe0, untyped, sure)]
pub fn music_player_set_voice_volume();

/// Sets the music player object's music volume (+0, 0-100, clamped), the registry's `cvolume`, and applies it to the 4 track slots (AIL_quick_set_volume, x*127/100, pan 63).
#[game_function(0x0040_ec00, untyped, sure)]
pub fn music_player_set_music_volume();

/// Unloads the track in a slot of the music player (this, slot) and clears the slot's name.
#[game_function(0x0040_ec70, thiscall, sure)]
pub fn music_unload(this: MusicPlayer, slot: u32);

/// Whether the game's archives have a music track ("%s.mp3"); change_location asks it first with the location's own name, right before it starts its music; hooked (resume_music.rs).
#[game_function(0x0040_ecd0, thiscall, sure, hook = replace)]
pub fn music_track_exists(this: MusicPlayer, name: Option<GameStr>) -> bool;

/// Plays a location's track (this, name, a double it ignores, 1 = for ever): unloads slots 1-3, loads it into slot 0 and starts it, unless slot 0 holds it already (it plays on); for "battle*" also loads "<name>_enemy" into slot 1.
#[game_function(0x0040_edc0, thiscall, sure)]
pub fn music_play_location(this: MusicPlayer, name: Option<GameStr>, a: u32, b: u32, forever: u32);

/// Loads a music track ("%s.mp3") into a slot of the music player and gives it to Miles (AIL_quick_load_mem).
#[game_function(0x0040_eed0, thiscall, sure, hook = replace)]
pub fn load_music(this: MusicPlayer, slot: u32, name: Option<GameStr>, once: u32);

/// The music player object (load_music's `this`).
#[game_struct]
pub struct MusicPlayer {
    /// The 4 track slots.
    #[at(0x28, stride = 0x3c)]
    slot: [MusicSlot],
}

/// A music player's track slot.
#[game_struct]
pub struct MusicSlot {
    /// The track's name (char[0x20]), what load_music compares before loading.
    #[at(0x0, inline)]
    name: GameStr,
}

/// Not 0 when Miles (the sound) is on.
pub const MILES_ON: Var<u32> = Var::at(0x0054_c47c);

/// Starts the music player's change to a slot (thiscall: slot, speed): change_location calls it with slot 3 (screenoff4) and 30; its fade runs in f_0040eff0.
#[game_function(0x0040_efc0, untyped, guess)]
pub fn music_crossfade_to();

/// Loads a sound file and plays it once at its own volume (x*127/100), centred: the dialogue's speech (MP3).
#[game_function(0x0040_f180, untyped, guess)]
pub fn play_speech();

/// Destroys a positional sound's sound object (sound_destroy) and marks it stopped.
#[game_function(0x0043_2570, untyped, sure)]
pub fn positional_sound_stop();

/// Starts a sound at a place: "%s.wav", volume and pan from the place (0x432a70), looping or once.
#[game_function(0x0043_25b0, untyped, sure)]
pub fn positional_sound_start();

/// Per frame: stops the sound once it no longer plays, else updates its volume and pan from its place.
#[game_function(0x0043_2720, untyped, sure)]
pub fn positional_sound_update();

/// The 16 slots positional sounds play in.
pub const SOUND_SLOTS: SoundSlots = SoundSlots(crate::value::fixed(0x0063_bd28));

/// `SOUND_SLOTS`: all of them.
#[game_struct]
pub struct SoundSlots {
    #[at(0x0, stride = 0x24)]
    slot: [SoundSlot],
}

/// A positional sound's slot (`positional_sound_start` fills it).
#[game_struct]
pub struct SoundSlot {
    /// Its sound object; 0: the slot is free.
    #[at(0x0)]
    sound: u32,
    /// Where it plays in the location.
    #[at(0x4, inline)]
    place: Point,
    /// The volume it was given. `sound_place_volume_pan` replaces it with the place's, at the start
    /// and at every update, unless the place is (0, 0, 0): elsewhere it changes nothing.
    #[at(0x14)]
    volume: f32,
}

/// Plays a sound by name at a place (x, y, z) at a volume, in the first free of the 16 sound slots; the slot (also when the place is too far away to start it), or -1 when all are busy; hooked (pain_god_shrieks.rs).
#[game_function(0x0043_27f0, cdecl, sure, hook = replace)]
pub fn sound_slot_play(name: GameStr, place: Var<f32>, volume: f32) -> i32;

/// A positional sound's volume and pan from its place: distance from the screen's centre (camera + 320.0, 240.0); full volume within 320 px, no pan within 320 px across.
#[game_function(0x0043_2a70, cdecl, sure, hook = replace)]
pub fn sound_place_volume_pan(place: Point, volume: Var<f32>, pan: Var<f32>);

/// The sound object: loads a sound file into memory and gives it to Miles (AIL_quick_load_mem).
#[game_function(0x0045_0340, untyped, sure)]
pub fn sound_create();

/// Stops the sound object (sound_stop) and unloads it (AIL_quick_unload).
#[game_function(0x0045_03a0, untyped, sure)]
pub fn sound_destroy();

/// Sets volume and pan (0, 63 or 126) and plays the sound object, looping or once (AIL_quick_play).
#[game_function(0x0045_0410, untyped, sure)]
pub fn sound_play();

/// Stops the sound object (AIL_quick_halt).
#[game_function(0x0045_0490, untyped, sure)]
pub fn sound_stop();

/// Whether the sound object still plays: AIL_quick_status is 3 (Miles' QSTAT_PLAYING).
#[game_function(0x0045_04b0, untyped, sure)]
pub fn sound_is_playing();

/// Sets the sound object's pan (0, 63 or 126; AIL_quick_set_volume).
#[game_function(0x0045_04f0, untyped, sure)]
pub fn sound_set_pan();

/// Sets the sound object's volume (AIL_quick_set_volume).
#[game_function(0x0045_0530, untyped, sure)]
pub fn sound_set_volume();

/// The effects' master volume, 0.0-1.0 (set_master_volume sets it).
pub const MASTER_VOLUME: Var<f64> = Var::at(0x0052_3ee0);

/// Sets the effects' master volume (double 0.0-1.0, clamped; MASTER_VOLUME): the registry's `mvolume` / 100.
#[game_function(0x0045_05a0, untyped, sure)]
pub fn set_master_volume();
