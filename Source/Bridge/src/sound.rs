//! Sound: sound objects (Miles), positional sounds, music and speech.

game_functions! {
    /// Sets the music player object's speech volume (+4, 0-100, clamped): the registry's `vvolume`; play_speech scales it to Miles' 0-127.
    sure 0x0040_ebe0 untyped music_player_set_voice_volume;
    /// Sets the music player object's music volume (+0, 0-100, clamped), the registry's `cvolume`, and applies it to the 4 track slots (AIL_quick_set_volume, x*127/100, pan 63).
    sure 0x0040_ec00 untyped music_player_set_music_volume;
    /// Loads a music track ("%s.mp3") into a slot of the music player and gives it to Miles (AIL_quick_load_mem).
    sure 0x0040_eed0 untyped load_music;
    /// Starts the music player's change to a slot (thiscall: slot, speed): change_location calls it with slot 3 (screenoff4) and 30; its fade runs in f_0040eff0.
    guess 0x0040_efc0 untyped music_crossfade_to;
    /// Loads a sound file and plays it once at its own volume (x*127/100), centred: the dialogue's speech (MP3).
    guess 0x0040_f180 untyped play_speech;
    /// Destroys a positional sound's sound object (sound_destroy) and marks it stopped.
    sure 0x0043_2570 untyped positional_sound_stop;
    /// Starts a sound at a place: "%s.wav", volume and pan from the place (0x432a70), looping or once.
    sure 0x0043_25b0 untyped positional_sound_start;
    /// Per frame: stops the sound once it no longer plays, else updates its volume and pan from its place.
    sure 0x0043_2720 untyped positional_sound_update;
    /// A positional sound's volume and pan from its place: distance from the screen's centre (camera + 320.0, 240.0); full volume within 320 px, no pan within 320 px across.
    sure 0x0043_2a70 untyped sound_place_volume_pan;
    /// The sound object: loads a sound file into memory and gives it to Miles (AIL_quick_load_mem).
    sure 0x0045_0340 untyped sound_create;
    /// Stops the sound object (sound_stop) and unloads it (AIL_quick_unload).
    sure 0x0045_03a0 untyped sound_destroy;
    /// Sets volume and pan (0, 63 or 126) and plays the sound object, looping or once (AIL_quick_play).
    sure 0x0045_0410 untyped sound_play;
    /// Stops the sound object (AIL_quick_halt).
    sure 0x0045_0490 untyped sound_stop;
    /// Whether the sound object still plays: AIL_quick_status is 3 (Miles' QSTAT_PLAYING).
    sure 0x0045_04b0 untyped sound_is_playing;
    /// Sets the sound object's pan (0, 63 or 126; AIL_quick_set_volume).
    sure 0x0045_04f0 untyped sound_set_pan;
    /// Sets the sound object's volume (AIL_quick_set_volume).
    sure 0x0045_0530 untyped sound_set_volume;
    /// Sets the effects' master volume (double 0.0-1.0, clamped; global 0x523ee0): the registry's `mvolume` / 100.
    sure 0x0045_05a0 untyped set_master_volume;
}
