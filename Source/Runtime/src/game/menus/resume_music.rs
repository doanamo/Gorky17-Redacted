//! resume_music.rs: the music goes on where it stopped (the setting `resume-music`).
//!
//! **The original:** the music player halts a track to change to another and starts the next one
//! from its beginning. So the exploration music began again after every battle, and in a battle
//! the player's track and the enemies' each began again at every turn. After a battle, a location
//! without a track of its own kept the battle summary's music (and the menu's, when loaded).
//!
//! **Here:** miles.rs tells where a track stops (`stopped`) and asks where one starts
//! (`start_at`). The exploration tracks and the battles' go on from there, fading in after the track before ends almost at once (audio.rs);
//! every other track (menus, cutscenes, victory) starts from its beginning as before.
//! `location_entered`, the hook on the first thing `change_location` asks about a location's
//! music, says when to start afresh: every track after a save was loaded or a new game started,
//! the battle tracks at each battle. It unloads the location's track then, because the original
//! lets a track play on when the next location has the same one. It also gives a location
//! without a track its area's (`04_city_factory`: `04_city`), as the original does for the port
//! and the museum.

use bridge::sound::{MusicPlayer, music_play_location, music_track_exists, music_unload};
use bridge::{Flow, GameStr};
use std::collections::HashMap;
use std::time::Duration;

/// The music of the places outside battle. A location `<track>_<name>` belongs to the track's area.
const EXPLORATION: [&str; 6] = ["01_port", "02_serwers", "03_museum", "03_museum_observator", "04_city", "05_laboratory"];

/// The music player's slot of a location's track (in a battle, the player's turn's; the
/// enemies' is the next).
const LOCATION_SLOT: u32 = 0;

#[derive(Default)]
pub struct ResumeMusic {
    on: bool,
    /// A save was loaded or a new game started: the next location's music starts afresh.
    fresh: bool,
    /// Where each track that goes on stopped, by its name in lowercase.
    stopped: HashMap<String, Duration>,
}

impl ResumeMusic {
    pub fn new(on: bool) -> ResumeMusic {
        ResumeMusic { on, ..Default::default() }
    }

    /// Track `name` stops at `at`.
    pub fn stopped(&mut self, name: &str, at: Duration) {
        if self.on && (is_battle_track(name) || EXPLORATION.contains(&name)) {
            self.stopped.insert(name.to_string(), at);
        }
    }

    /// Where track `name` starts.
    pub fn start_at(&self, name: &str) -> Duration {
        self.stopped.get(name).copied().unwrap_or_default()
    }

    /// Forgets the tracks that start from their beginning in the location entered: all of them
    /// (`fresh`) or the battles'.
    fn forget(&mut self, fresh: bool) {
        self.stopped.retain(|name, _| !fresh && !is_battle_track(name));
    }
}

/// The battles' tracks: `battle`, `battle2`, `battle3` and the enemies' (`battle_enemy`, ...).
fn is_battle_track(name: &str) -> bool {
    name.starts_with("battle")
}

/// The track of the area a location outside battle belongs to.
fn area_track(location: &str) -> Option<&'static str> {
    EXPLORATION.into_iter().find(|track| location.strip_prefix(track).is_some_and(|rest| rest.starts_with('_')))
}

/// A save is being loaded or a new game started.
pub fn game_started() {
    crate::state().resume_music.fresh = true;
}

/// Hook on `music_track_exists`, which `change_location` calls first with the name of the
/// location entered, right before it starts its music. Its other calls name a track.
pub fn location_entered(player: MusicPlayer, name: Option<GameStr>) -> Flow<bool> {
    let exists = music_track_exists::original(player, name);
    let Some(location) = name.filter(|_| crate::state().resume_music.on).map(|n| n.to_string_lossy().to_ascii_lowercase()) else {
        return Flow::Done(exists);
    };
    if !location.starts_with(|c: char| c.is_ascii_digit()) {
        return Flow::Done(exists);
    }
    let battle = crate::testing::battle_replay::is_battle_folder(location.as_bytes());
    let fresh = std::mem::take(&mut crate::state().resume_music.fresh);
    if fresh || battle {
        music_unload(player, LOCATION_SLOT); // notes where it stopped, so forget after it
        crate::state().resume_music.forget(fresh);
    }
    if let (false, false, Some(track)) = (exists, battle, area_track(&location)) {
        bridge::with_game_str(track.as_bytes(), |track| music_play_location(player, Some(track), 0, 0, 1));
    }
    Flow::Done(exists)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exploration_and_battle_tracks_go_on() {
        let at = Duration::from_secs(90);
        let mut m = ResumeMusic::new(true);
        for name in ["04_city", "battle2", "battle2_enemy", "menu", "victory"] {
            m.stopped(name, at);
        }
        assert_eq!(["04_city", "battle2", "battle2_enemy"].map(|n| m.start_at(n)), [at; 3]);
        assert_eq!(["menu", "victory", "01_port"].map(|n| m.start_at(n)), [Duration::ZERO; 3]);
        // A battle starts its own tracks afresh, a loaded save every track.
        m.forget(false);
        assert_eq!(["04_city", "battle2", "battle2_enemy"].map(|n| m.start_at(n)), [at, Duration::ZERO, Duration::ZERO]);
        m.forget(true);
        assert_eq!(m.start_at("04_city"), Duration::ZERO);
        // Off: nothing goes on.
        let mut off = ResumeMusic::new(false);
        off.stopped("04_city", at);
        assert_eq!(off.start_at("04_city"), Duration::ZERO);
    }

    #[test]
    fn locations_have_their_areas_track() {
        assert_eq!(area_track("04_city_factory"), Some("04_city"));
        assert_eq!(area_track("05_laboratory_duty"), Some("05_laboratory"));
        assert_eq!(area_track("04_city"), None);
        assert_eq!(area_track("04__city_highway"), None);
    }
}
