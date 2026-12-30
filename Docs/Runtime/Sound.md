# Sound

## Miles Sound System: what the game calls
Entry points: `miles.rs`, `audio.rs`, `ffmpeg.rs`.
- **Quick API only:** the game starts Miles at 44.1 kHz, 16-bit stereo, no MIDI, and shuts it down around every video.
  Shutdown stops sounds but keeps them loaded.
- **Formats:** effects are WAV (mono, 22,050 Hz, 16-bit); music is MPEG-1 Layer III 44.1 kHz; dialogue speech is MPEG-2
  Layer III mono. All loaded whole from memory.
- **One effect the original never plays:** `portcrow1` (0.6 s, a random ambient sound at two places of `04_city`) is in
  Microsoft's ADPCM (WAV format 2, 4 bits), the only one of the 802 WAVs. The game's MSS32.DLL takes PCM, IMA ADPCM
  (0x11) and MP3 (0x55) and refuses it ("Unsupported wave file format."). The port decodes it (`fix-missing-sounds`); macOS's
  `afconvert -d LEI16` gives the same samples, but for the last block's padding, which the file's `fact` length cuts.
- **Status follows the clock**, not the device: the dialogue waits on "is playing", so status must be identical in every
  deterministic run.

## Mixer and output
- **Voices add like Miles':** samples can clip where voices overlap; this is the original's behaviour.
- **Stopping fades out over 10 ms:** the game routinely starts and immediately halts sounds (e.g. the click when loading
  a save); a hard cut would click.
- **Music off and on (Cmd+M)** fades only the mixer's music voices (0.25 s), so the game keeps playing and crossfading
  its tracks unaware, and the music comes back where it has got to. A music voice is any sound Miles loads while
  `load_music` (`f_0040eed0`) runs: the game loads every track there and nothing else, and speech and video sound stay
  audible. The setting is not saved. Cmd+M is free: winit's menu has no Minimize item (Cmd+M usually minimises a Mac
  window). Check: the mixer's unit test; input scripts can't send Cmd+M, so hearing it needs a real run.
- **Deterministic and background runs open no device.** Recordings of the same deterministic run are byte-identical
  (`TestRuntime.sh golden`).

## Volume options
- **The game applies its own volumes** from the registry (`mvolume` effects master, `cvolume` music, `vvolume` speech).
- **The `sound` switch only mutes effects;** music and speech keep playing. Original behaviour, kept.
- **Videos follow the effects master:** the original never sets a volume on the video's audio and plays it at full
  level. The options screen can't open during a video, so reading the level at start suffices.
- **Check:** `TestRuntime.sh golden` and `newgame` (all volumes 0: silence).

## Positional sounds
- **The volume a sound is given changes nothing:** the game stores it in the sound's slot, but the volume from the
  sound's distance replaces it, at the start and at every update (`sound_place_volume_pan`, `f_00432a70`). To play one
  sound more quietly, lower what that function returns.
- **A sound too far away at its start never starts,** though `sound_slot_play` (`f_004327f0`) still returns the slot
  that stayed free. How far sounds are heard: `Widescreen.md`, "Positional sounds".

### The Pain Gods' shriek
- **Original:** `pain_idle.wav` (0.76 s, at full scale, as loud as their cry when hit; their wing beats are about 25 dB
  quieter) belongs to one of their three idle animations, `AMB2`, chosen one time in five. So each shrieks about every
  6 to 7 seconds, and the nine of `03__museum_chopper` without a pause.
- **Port** (`pain_god_shrieks.rs`): one shriek at a time, at half volume, the next one at least 3 to 7 seconds after its start,
  drawn anew each time: with nine Pain Gods one is always ready, so a fixed gap would make a rhythm. The random numbers
  are the port's own, as the game's decide the battle. The animation plays on without its sound. One too far away to be
  heard doesn't count.
- **Check:** `--level 03__museum_chopper --headless --deterministic --trace-game` prints each shriek with its tick and
  whether it was heard.

## Menu sounds
- **Two sounds, in `common/sound.dat`:** the main and Escape menus play `menu1.wav` when the marked item changes and
  `click.wav` when one is chosen or the menu goes back (Escape, a right click), both at full volume under the effects
  master. The mouse marks an item only when it has moved, and the mark stays when it leaves the items, so coming back
  to the same one is silent. A save slot plays `keyaccept.wav` instead, when its save is loaded or has been written.
- **The inventory** plays `itemchoose.wav` as an item is picked.
- **The launcher uses these four** ("The launcher" in `Runtime/Settings.md`).

## Music: GOG's soundtrack
Entry point `soundtrack.rs`.
- **The game's music:** 22 tracks, 128 kbps, clipped at mastering, in `dat/common/voice.dat`, plus `screenoff4`, a short
  mono loading sting.
- **GOG's OST:** the same pieces at 320 kbps, mastered 1.5–7.5 dB louder; not a better master (neither has content above
  16 kHz), just fewer codec artefacts. 10 tracks differ in length by up to 1.7 s; the game never reads track lengths, so
  only loop points shift.
- **Loudness** is matched to the game's track RMS without exceeding full scale.
- **Not checked:** `screenoff4` loaded through the music path.

## Music: going on where it stopped
Entry point `resume_music.rs`.
- **The music player** has a location's track in slot 0, in a battle the enemies' (`<track>_enemy`) in slot 1, one-off
  music (victory, game over, level-up) in slot 2 and `screenoff4` in slot 3. A change of slot halts the old track and
  plays the new one from its beginning; only its counter fades, not the volume. Entering a battle replaces the
  exploration track in slot 0, and leaving it loads that track anew.
- **Same track, no restart:** a location whose track slot 0 already holds lets it play on, also when a save is loaded
  there.
- **Which track:** the location's own name, else `01_port` and `03_museum` for `01_port_*` and `03_museum_*`, else in a
  battle `battle3` for a boss and `battle` or `battle2` at random. Other locations without a track (`04_city_*`,
  `05_laboratory_*`) change nothing, so after a battle the original loops the summary's `statistics` there, and the
  menu's music after a load from the menu.
- **Port** (`resume-music`): where an exploration or battle track stops is kept by its name, and it fades in from there
  over 0.75 s, gently at both ends. Any stopped track ends almost at once (a 0.15 s fade), not in a crossfade: the
  user's choice, by ear. A track starting from its beginning keeps its own attack, and a video's start cuts the music
  short. A loaded save (also the retry after a lost battle) or a new game forgets every position, a battle's start those
  of the battle tracks; both unload slot 0 so that the track starts again even when it is the same. The city's and
  laboratory's other locations get their area's track.
- **Check:** unit tests; `--trace` prints each start with its position (`sound … plays for ever at … ms from … ms`): the
  new game save with `End turn` clicks, `--victory` and the summary's Close shows the turns' tracks and the way back.
