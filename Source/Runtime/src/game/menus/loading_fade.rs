//! loading_fade.rs: after every loading screen the location fades in smoothly from black, its
//! interface with it.
//!
//! **The original** has no fade after a location change, a new game or a battle's start: the first
//! frame follows the loading screen at full brightness. Only a loaded save fades in
//! (`fade_to` from `FADE_LEVEL` 1), a step each tick, ten in all, so a third of a second in ten
//! visible jumps. That fade is a dark quad in the frame, under what the window draws over it: the
//! panel, the portraits and the letters stood at full brightness over the black location.
//!
//! **Here** the end of the loading screen (`stop_loading_animation`) starts a fade of our own: the
//! window darkens the finished frame, everything on it included (`display::set_dark`), by a share
//! worked out for each drawn frame, eased at both ends. It starts with the location's first frame
//! shown, after those the spinner covers (loading.rs), and a slow frame moves it on by
//! `LONGEST_FRAME` at most.
//!
//! **Not after a battle:** there the game has no loading screen, but cross-fades from the battle to
//! the location itself (`fade_draw`), with `stop_loading_animation` called before. That fade
//! (battle_return.rs) is the only one (`game_fades`); ours after it turned the location black and
//! faded it in again.
//!
//! **The game's own fade** runs on meanwhile, only its quad is not drawn (`FADE_LEVEL` is 0 during
//! the drawing), so what waits for it (scripts, replays, `camera_return.rs`) sees no difference. A
//! script that turns the screen dark is left alone, and so are the original's looks (F1).

use bridge::fades::{FADE_LEVEL, FADE_TARGET};
use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};
use std::cell::Cell;

/// How long the fade takes, in seconds.
const LENGTH: f64 = 0.6;
/// The most one frame moves it on, in seconds.
const LONGEST_FRAME: f64 = 0.05;

/// How far a fade over drawn frames is.
#[derive(Clone, Copy)]
pub(super) struct Progress {
    /// In seconds, and when that was (None: no frame yet).
    done: f64,
    last: Option<f64>,
}

impl Progress {
    pub(super) const WAITING: Progress = Progress { done: 0.0, last: None };

    /// Moves it on to the frame at `now` (seconds): the seconds done, 0 at its first frame.
    pub(super) fn step(&mut self, now: f64) -> f64 {
        if let Some(last) = self.last {
            self.done += (now - last).clamp(0.0, LONGEST_FRAME);
        }
        self.last = Some(now);
        self.done
    }
}

/// A fade that waits for the location's first frame or runs.
#[derive(Clone, Copy)]
struct Fade {
    progress: Progress,
    /// The game's own fade in, running when ours started, is not drawn.
    instead: bool,
}

impl Fade {
    const WAITING: Fade = Fade { progress: Progress::WAITING, instead: false };

    /// How dark the frame is: 1 black, 0 as it is; no jump in speed at either end.
    fn dark(&self) -> f32 {
        let t = (self.progress.done / LENGTH).min(1.0);
        (1.0 - t * t * (3.0 - 2.0 * t)) as f32
    }
}

thread_local! {
    static FADE: Cell<Option<Fade>> = const { Cell::new(None) };
    /// The game's level while the drawing has 0 instead.
    static GAME_LEVEL: Cell<Option<f32>> = const { Cell::new(None) };
}

/// Part of the hook on `stop_loading_animation`: a location has loaded.
pub fn loaded() {
    if crate::state().loading_fade {
        FADE.set(Some(Fade::WAITING));
    }
}

/// Part of the hook on `fade_draw`: the game fades the location in itself, so ours is dropped.
pub fn game_fades() {
    if FADE.take().is_some() && crate::state().trace_game {
        eprintln!("  loading fade: none, the game cross-fades");
    }
}

/// Before `draw_screen`: how dark the window shows this frame.
pub fn before_draw() {
    if crate::game::menus::loading::held() {
        return;
    }
    let Some(mut fade) = FADE.get().filter(|_| CURRENT_SCREEN.get() == SCREEN_LOCATION) else { return };
    if crate::render::original_look::live() {
        FADE.set(None);
        return;
    }
    let s = crate::state();
    let (level, brightens) = (FADE_LEVEL.get(), FADE_TARGET.get() == 0.0);
    fade.instead = brightens && level > 0.0 && (fade.instead || fade.progress.last.is_none());
    // The time of the refresh, as everything drawn between ticks (frame_time.rs).
    fade.progress.step(s.frame_time().as_secs_f64());
    if fade.instead {
        GAME_LEVEL.set(Some(level));
        FADE_LEVEL.set(0.0);
    }
    let dark = fade.dark();
    crate::platform::mac::display::set_dark(dark);
    if s.trace_game {
        eprintln!("  loading fade: dark {dark:.3}, the game's {level:.2}{}", if fade.instead { " not drawn" } else { "" });
    }
    FADE.set((dark > 0.0).then_some(fade));
}

/// After `draw_screen`: the game's level back.
pub fn after_draw() {
    crate::platform::mac::display::set_dark(0.0);
    if let Some(level) = GAME_LEVEL.take() {
        FADE_LEVEL.set(level);
    }
}

/// The level of the game's own fade, during the drawing too.
pub fn game_level() -> f32 {
    GAME_LEVEL.get().unwrap_or_else(|| FADE_LEVEL.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_brightens_evenly_from_black_to_the_picture() {
        let mut fade = Fade::WAITING;
        fade.progress.step(7.0);
        assert_eq!(fade.dark(), 1.0, "the first frame is black");
        let mut last = 1.0;
        for frame in 1..=36 {
            fade.progress.step(7.0 + frame as f64 / 60.0);
            let dark = fade.dark();
            assert!(dark < last && last - dark < 0.05, "frame {frame}: {last} to {dark}");
            last = dark;
        }
        assert!(last < 1e-6, "over after {LENGTH} s: {last}");
    }

    #[test]
    fn a_slow_frame_does_not_skip_it() {
        let mut fade = Fade::WAITING;
        fade.progress.step(1.0);
        fade.progress.step(3.0);
        assert!(fade.dark() > 0.9);
    }
}
