//! soundtrack.rs: GOG's soundtrack release (the "OST", 320 kbps MP3) played instead of the game's
//! own music (128 kbps MP3), when the user has put it in `Soundtrack/` in the root (the setting `soundtrack-folder`).
//!
//! **The original:** the music player's `load_music` (`f_0040eed0`: slot, name, a play-once
//! flag) returns at once if the slot already holds that track; otherwise it reads
//! `"<name>.mp3"` from the game's archives (`dat/common/voice.dat`: 22 tracks and `screenoff4`)
//! and hands the bytes to `AIL_quick_load_mem` straight away, when Miles is on.
//! Nothing in the game asks a music track how long it is (the only `AIL_quick_status` caller is
//! the positional sounds' check, `f_004504b0`), so a track of another length changes only where
//! it ends or loops, not the game's timing.
//!
//! **The hook** (on `load_music`, the original always runs, called from the hook): when the
//! original will load a track, its name is noted; Miles' `AIL_quick_load_mem` (miles.rs) then takes the note
//! and, if the soundtrack has that track, decodes the OST file instead of the game's bytes.
//! **At the game's loudness:** the OST is mastered 1.5–7.5 dB louder than the game's tracks (victory 0.8 dB
//! quieter), which put the music too loud against the effects and speech, so each track is
//! scaled to the same RMS as the game's track it replaces (never above full scale), measured
//! once per track. `--no-match-soundtrack-volume` plays the OST as mastered.
//!
//! **Which file:** in the folder, a file named like the game's track (`menu.mp3`: anyone's own
//! replacement) or GOG's name for it (`01 Start Menu Theme.mp3`: the number and the separators
//! before the title are ignored, as is case). The folder is the setting `soundtrack-folder`;
//! `--no-high-quality-soundtrack` plays the game's own music (the tests do, so a soundtrack present doesn't
//! change their sound).
//!
//! **Music marked as music:** whatever Miles loads while the original runs is a music track, so
//! miles.rs marks it with the track's name, the soundtrack's or the game's, for Cmd+M (audio.rs,
//! music on and off) and for going on where it stopped (resume_music.rs).

use bridge::sound::{MILES_ON, MusicPlayer};
use bridge::{Flow, GameStr};
use std::collections::HashMap;
use std::path::PathBuf;

/// The game's track names and GOG's titles for them (`Tools/Analysis/Scripts/CompareMusic.py`
/// compared each pair: the same piece, aligned within 0.1 s, except `01_port`, 1 s).
const TITLES: [(&str, &str); 23] = [
    ("menu", "Start Menu Theme"),
    ("01_port", "Port"),
    ("02_serwers", "Sewers"),
    ("03_museum", "Museum"),
    ("03_museum_observator", "Museum Observator"),
    ("04_city", "City"),
    ("05_laboratory", "Laboratory"),
    ("cutscene_orders", "Orders"),
    ("cutscene_mistery", "Mystery 01"),
    ("cutscene_mistery2", "Mystery 02"),
    ("cutscene_mcfadden", "Joan McFadden"),
    ("screenoff4", "Loading"),
    ("battle", "Battle Theme 01 Player Turn"),
    ("battle_enemy", "Battle Theme 01 Enemy Turn"),
    ("battle2", "Battle Theme 02 Player Turn"),
    ("battle2_enemy", "Battle Theme 02 Enemy Turn"),
    ("battle3", "Battle Theme 03 Player Turn"),
    ("battle3_enemy", "Battle Theme 03 Enemy Turn"),
    ("victory", "Victory"),
    ("gameover", "Game Over"),
    ("upgradeparameters", "Level Up"),
    ("statistics", "Statistics"),
    ("credits", "Credits"),
];

/// The game's music flag: Miles started (load_music loads only then).

#[derive(Default)]
pub struct Soundtrack {
    /// The folder to look in; None with the soundtrack off.
    folder: Option<PathBuf>,
    /// The track load_music is about to give to AIL_quick_load_mem.
    pending: Option<String>,
    /// load_music's original is running: what Miles loads now is this track (lowercase).
    loading: Option<String>,
    /// The OST as mastered, not at the game's loudness (match-soundtrack-volume off).
    own_levels: bool,
    /// Decoded OST tracks, levelled, by game name (None: none in the folder or not decodable),
    /// so a track the game loads again (a location visited again) is decoded once.
    cache: HashMap<String, Option<std::sync::Arc<Vec<i16>>>>,
}

impl Soundtrack {
    /// From the settings (main.rs): the soundtrack in `folder`, or none with `original`.
    pub fn new(original: bool, folder: &std::path::Path, own_levels: bool) -> Soundtrack {
        let folder = (!original).then(|| std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf()));
        Soundtrack { folder, own_levels, ..Default::default() }
    }
}

/// Hook on `load_music` (f_0040eed0): notes the name when the original will load it, then runs
/// the original, marking what it loads as music.
pub fn load_music(player: MusicPlayer, slot: u32, name: Option<GameStr>, once: u32) -> Flow {
    note_track(player, slot, name);
    crate::state().soundtrack.loading = Some(name.map(read_name).unwrap_or_default().to_ascii_lowercase());
    bridge::sound::load_music::original(player, slot, name, once);
    let st = &mut crate::state().soundtrack;
    st.loading = None;
    st.pending = None;
    Flow::Done(())
}

/// The track load_music's original is loading (miles.rs: the sound loaded now is that music).
pub fn loading_music() -> Option<String> {
    crate::state().soundtrack.loading.clone()
}

/// Notes the track load_music's original will load, when the soundtrack is on.
fn note_track(player: MusicPlayer, slot: u32, name: Option<GameStr>) {
    let st = &mut crate::state().soundtrack;
    st.pending = None;
    if st.folder.is_none() || MILES_ON.get() == 0 {
        return;
    }
    let Some(name) = name else { return };
    let name = read_name(name);
    // The original's own check: the slot already holds this track.
    if read_name(player.slot(slot).name()).eq_ignore_ascii_case(&name) {
        return;
    }
    st.pending = Some(name);
}

/// A track's name, at most 0x20 bytes (a slot's buffer).
fn read_name(name: GameStr) -> String {
    name.to_bytes().into_iter().take(0x20).map(char::from).collect()
}

/// For AIL_quick_load_mem (miles.rs), given the game's track (`game`, its MP3 bytes): the OST's
/// samples instead, if load_music noted a track and the soundtrack has it. Always takes the note.
pub fn replacement(game: &[u8]) -> Option<std::sync::Arc<Vec<i16>>> {
    let st = &mut crate::state().soundtrack;
    let name = st.pending.take()?.to_ascii_lowercase();
    if let Some(found) = st.cache.get(&name) {
        return found.clone();
    }
    let own_levels = st.own_levels;
    let found = st.folder.as_ref().and_then(|f| find(f, &name)).and_then(|path| match load(&path, (!own_levels).then_some(game)) {
        Ok((samples, db)) => {
            eprintln!(
                "gorky17: music: {name} from {} ({:.2} s, {})",
                path.display(),
                samples.len() as f64 / 2.0 / crate::platform::mac::ffmpeg::MIX_RATE as f64,
                match db {
                    Some(db) => format!("{db:+.1} dB to the game's loudness"),
                    None => "as mastered".to_string(),
                }
            );
            Some(std::sync::Arc::new(samples))
        }
        Err(e) => {
            eprintln!("gorky17: warning: music: {}: {e}; the game's own track plays", path.display());
            None
        }
    });
    st.cache.insert(name, found.clone());
    found
}

/// The file for the game's track `name` (lowercase) in `folder`, if there is one.
fn find(folder: &std::path::Path, name: &str) -> Option<PathBuf> {
    let title = TITLES.iter().find(|(n, _)| *n == name).map(|(_, t)| t.to_ascii_lowercase());
    let mut found = None;
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let file = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let Some(stem) = file.strip_suffix(".mp3") else { continue };
        if stem == name {
            return Some(entry.path()); // the game's own name wins
        }
        let bare = stem.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, ' ' | '-' | '.' | '_'));
        if title.as_deref() == Some(bare) {
            found = Some(entry.path());
        }
    }
    found
}

/// The OST file decoded into the mixer's format; with the game's track (MP3 bytes), scaled to
/// its loudness, and the gain in dB.
fn load(path: &std::path::Path, game: Option<&[u8]>) -> Result<(Vec<i16>, Option<f64>), String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut samples = crate::platform::mac::ffmpeg::decode_mp3(mpeg_frames(&data))?;
    let Some(game) = game else { return Ok((samples, None)) };
    let game = crate::platform::mac::ffmpeg::decode_mp3(game)?;
    let gain = level_gain(&game, &samples);
    for v in samples.iter_mut() {
        *v = (*v as f64 * gain).round().clamp(-32768.0, 32767.0) as i16;
    }
    Ok((samples, Some(20.0 * gain.log10())))
}

/// The gain that gives `ost` the RMS of `game`, but never takes its peak above full scale.
fn level_gain(game: &[i16], ost: &[i16]) -> f64 {
    let power = |s: &[i16]| s.iter().map(|&v| (v as f64) * (v as f64)).sum::<f64>() / s.len().max(1) as f64;
    let (pg, po) = (power(game), power(ost));
    let peak = ost.iter().map(|&v| (v as i32).unsigned_abs()).max().unwrap_or(0).max(1) as f64;
    let gain = if pg > 0.0 && po > 0.0 { (pg / po).sqrt() } else { 1.0 };
    gain.min(32767.0 / peak)
}

/// The MPEG audio frames of an MP3 file: without its ID3v2 tag at the start (GOG's files have
/// one; a picture in it could look like frames) and its ID3v1 tag at the end.
fn mpeg_frames(data: &[u8]) -> &[u8] {
    let mut start = 0;
    if data.len() >= 10 && &data[0..3] == b"ID3" {
        let size = data[6..10].iter().fold(0usize, |a, &b| (a << 7) | (b & 0x7f) as usize);
        let footer = if data[5] & 0x10 != 0 { 10 } else { 0 };
        start = (10 + size + footer).min(data.len());
    }
    let mut end = data.len();
    if end >= start + 128 && &data[end - 128..end - 125] == b"TAG" {
        end -= 128;
    }
    &data[start..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_cut_off() {
        let mut f = b"ID3\x03\x00\x00\x00\x00\x00\x02xy".to_vec();
        f.extend_from_slice(&[0xff, 0xfb, 1, 2]);
        let mut tag = b"TAG".to_vec();
        tag.resize(128, 0);
        f.extend_from_slice(&tag);
        assert_eq!(mpeg_frames(&f), &[0xff, 0xfb, 1, 2]);
        assert_eq!(mpeg_frames(&[0xff, 0xfb]), &[0xff, 0xfb]);
    }

    #[test]
    fn levels_match_the_game_and_never_clip() {
        // Twice as loud: halved (-6 dB). Quieter with room: raised. Quieter at full scale: kept.
        assert!((level_gain(&[1000, -1000], &[2000, -2000]) - 0.5).abs() < 1e-9);
        assert!((level_gain(&[2000, -2000], &[1000, -1000]) - 2.0).abs() < 1e-9);
        assert!(level_gain(&[20000, -20000], &[32767, 0, 0, 0]) <= 1.0);
    }

    #[test]
    fn files_are_found_by_game_name_or_gog_title() {
        let dir = std::env::temp_dir().join(format!("gorky17_soundtrack_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["01 Start Menu Theme.mp3", "13 Battle Theme 01 Player Turn.mp3", "14 Battle Theme 01 Enemy Turn.mp3", "victory.mp3", "19 Victory.mp3"] {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        let name = |n: &str| find(&dir, n).map(|p| p.file_name().unwrap().to_string_lossy().into_owned());
        assert_eq!(name("menu").as_deref(), Some("01 Start Menu Theme.mp3"));
        assert_eq!(name("battle").as_deref(), Some("13 Battle Theme 01 Player Turn.mp3"));
        assert_eq!(name("battle_enemy").as_deref(), Some("14 Battle Theme 01 Enemy Turn.mp3"));
        assert_eq!(name("victory").as_deref(), Some("victory.mp3"));
        assert_eq!(name("credits"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
