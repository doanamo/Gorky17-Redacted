//! idle_lines.rs: the heroes' idle lines in turn.
//!
//! **Original:** out of battle, after a minute without a click or a key, the active hero says an
//! idle line (`walk_mode_idle_check`), once a minute. Only Sullivan, Ovitz and Trantigne have
//! one, so a player hears the line of the hero they play and, with any other hero, none.
//!
//! **The change:** once the time is up, one of the three speaks, whoever is active: at random,
//! but each who is there once before anyone speaks again, and nobody twice in a row unless there
//! alone. Ovitz still drinks first, himself. The time, what starts it again and the party of at
//! least two it needs stay the game's.
//! `--no-idle-lines-in-turn` leaves the line to the active hero.

use std::cell::RefCell;
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

use bridge::characters::{character_play_animation, character_queue_await_animation};
use bridge::dialogue::{IDLE_TICKS, WalkMode, dialogue_start, ovitz_idle_line};
use bridge::heroes::{ACTIVE_HERO, Hero, PARTY};
use bridge::input::{LEFT_BUTTON, RIGHT_BUTTON, any_key_pressed, mouse_button_held};
use bridge::{Flow, with_game_str};

/// The heroes with an idle line, and the line's section.
const SPEAKERS: [(&str, &str); 3] = [("Sullivan", "idle_su_01"), OVITZ, ("Trantigne", "idle_tr_01")];
const OVITZ: (&str, &str) = ("Ovitz", "idle_ov_01");

/// Who has spoken, by their place in `SPEAKERS`.
#[derive(Default)]
struct Round {
    spoken: [bool; SPEAKERS.len()],
    last: Option<usize>,
}

thread_local! {
    static ROUND: RefCell<Round> = RefCell::default();
}

impl Round {
    /// Who speaks now of those `here`, `luck` choosing among those who have not spoken yet; once
    /// all have, a new round starts, not with its last speaker. None when nobody is here.
    fn next(&mut self, here: &[usize], luck: u64) -> Option<usize> {
        let mut waiting: Vec<usize> = here.iter().copied().filter(|&i| !self.spoken[i]).collect();
        if waiting.is_empty() {
            self.spoken = Default::default();
            waiting = here.iter().copied().filter(|&i| here.len() == 1 || self.last != Some(i)).collect();
        }
        let i = *waiting.get(luck.checked_rem(waiting.len() as u64)? as usize)?;
        self.spoken[i] = true;
        self.last = Some(i);
        Some(i)
    }
}

/// A number from the clock: a different one each time, but the same in every `--deterministic` run.
/// Not the game's `rand`, whose numbers the battles share.
fn luck() -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one(crate::state().clock.now())
}

/// Hook on `walk_mode_idle_check`: the game's own until the time is up, then the line of whoever's
/// turn it is.
pub fn check(mode: WalkMode) -> Flow<bool> {
    let due = mode.idle_ticks().get() > IDLE_TICKS
        && PARTY.count().get() >= 2
        && mouse_button_held(LEFT_BUTTON | RIGHT_BUTTON) == 0
        && any_key_pressed(0) == 0;
    let Some(active) = ACTIVE_HERO.get().filter(|_| due) else { return Flow::RunOriginal };
    if crate::state().original_idle_lines {
        eprintln!("gorky17: idle line: left to the active hero, {}", active.name_text());
        return Flow::RunOriginal;
    }
    mode.idle_ticks().set(0);
    let here: Vec<(usize, Hero)> = (0..SPEAKERS.len()).filter_map(|i| Some((i, present(SPEAKERS[i].0)?))).collect();
    let places: Vec<usize> = here.iter().map(|h| h.0).collect();
    let next = ROUND.with(|r| r.borrow_mut().next(&places, luck()));
    let Some(&(i, hero)) = here.iter().find(|h| Some(h.0) == next) else {
        eprintln!("gorky17: idle line: nobody here has one ({} is active)", active.name_text());
        return Flow::Done(false);
    };
    eprintln!("gorky17: idle line: {} speaks ({} is active)", SPEAKERS[i].0, active.name_text());
    speak(hero, SPEAKERS[i]);
    Flow::Done(true)
}

/// The party's hero of this name, if there: `party_refresh` leaves out one who is away, dead or
/// not present (`DisableHeroes`), but only when it runs.
fn present(name: &str) -> Option<Hero> {
    let party = (0..PARTY.count().get()).filter_map(|i| PARTY.hero(i).get());
    party.into_iter().find(|h| h.is_named(name.as_bytes()) && h.object().enabled().get() != 0 && h.away().get() == 0 && h.deleted().get() == 0)
}

/// The hero's line, started as the game does.
fn speak(hero: Hero, speaker: (&str, &str)) {
    if speaker == OVITZ {
        let ovitz = hero.character();
        with_game_str(b"medicine", |name| character_play_animation(ovitz, name, 0, 1, 0));
        character_queue_await_animation(ovitz);
        ovitz.queue_callback(ovitz_idle_line::FUNCTION);
        return;
    }
    let section = speaker.1;
    with_game_str(section.as_bytes(), |section_name| {
        with_game_str(format!("{section}.dlg").as_bytes(), |file| {
            with_game_str(b"no name", |name| dialogue_start(section_name, file, name, 0, 1));
        });
    });
}
