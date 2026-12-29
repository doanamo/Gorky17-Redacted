//! battle_return.rs: after a battle the location already moves while the battle's picture fades
//! out over it (the setting `live-battle-return`).
//!
//! **The original** (`change_location`) fades the battle to grey, loads the location, draws it
//! once, copies that frame and cross-fades from the grey battle to the copy, 20 ticks. No tick of
//! the location runs meanwhile: it stood still for two thirds of a second, then everything that
//! moves (the heroes, the mist, the light) jumped from the copy to the first frame drawn live.
//!
//! **Here** the game's cross-fade is cut to a single tick, which shows the grey battle unchanged
//! (`fade_share`), so `change_location` returns to the main loop at once. The window then draws
//! the grey battle over the location's own frames (`display::set_fade`), over the interface too,
//! less opaque at every one of them, for as long as the game's fade would have taken.
//!
//! The game's own fade stays where the battle's picture isn't known in full colour
//! (render/screen_copies.rs): the original's looks, the Software Renderer, `--no-full-colour`.

use super::loading_fade::Progress;
use crate::platform::mac::display::{FadePicture, SharedTexture, set_fade};
use bridge::fades::BATTLE_FADE_TICKS;
use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};
use std::cell::RefCell;

/// The game's ticks a second.
const TICKS: f64 = 30.0;
/// The game's copy of the battle in grey (`screen_copy_for_fade`), which its fade starts from.
const GREY_BATTLE: usize = 1;

/// The battle's picture fading out.
struct Return {
    battle: SharedTexture,
    /// The game's own length of the fade, in ticks.
    ticks: i32,
    /// None while `change_location` still runs, with its fade cut short.
    progress: Option<Progress>,
}

thread_local! {
    static RETURN: RefCell<Option<Return>> = const { RefCell::new(None) };
}

/// How opaque the battle's picture is `done` seconds into a fade of `ticks`: evenly less, as the game's.
fn opacity(done: f64, ticks: i32) -> f32 {
    (1.0 - done * TICKS / ticks.max(1) as f64).clamp(0.0, 1.0) as f32
}

/// Part of the hook on `stop_loading_animation`: another location has loaded, so a fade still
/// running is over.
pub fn location_loaded() {
    RETURN.take();
}

/// Part of the hook on `screen_copy_for_fade`, for the copy of the location a battle leads back
/// to: the game reads the length of its fade next.
pub fn location_copied() {
    let s = crate::state();
    if !s.live_battle_return || crate::render::original_look::live() {
        return;
    }
    let Some(battle) = s.ddraw.metal.as_ref().and_then(|r| r.kept_screen_copy(GREY_BATTLE)) else { return };
    let ticks = BATTLE_FADE_TICKS.get();
    BATTLE_FADE_TICKS.set(1);
    RETURN.set(Some(Return { battle: SharedTexture(battle), ticks, progress: None }));
    super::loading_fade::game_fades();
}

/// Part of the hook on `fade_draw`: the share (of 256) of the first picture to draw, all of the
/// battle's in the fade cut short.
pub fn fade_share(share: u32) -> u32 {
    let cut = RETURN.with_borrow(|r| r.as_ref().is_some_and(|r| r.progress.is_none()));
    if cut { 256 } else { share }
}

/// Part of the hook on `screen_copy_free`: the game's fade is over, ours starts with the next frame.
pub fn copies_freed() {
    RETURN.with_borrow_mut(|r| {
        if let Some(r) = r.as_mut().filter(|r| r.progress.is_none()) {
            BATTLE_FADE_TICKS.set(r.ticks);
            r.progress = Some(Progress::WAITING);
        }
    });
}

/// Before `draw_screen`: the battle's picture over this frame.
pub fn before_draw() {
    RETURN.with_borrow_mut(|r| {
        let Some(Return { battle, ticks, progress: Some(progress) }) = r else { return };
        let s = crate::state();
        // The time of the refresh, as everything drawn between ticks (frame_time.rs).
        let opacity = opacity(progress.step(s.frame_time().as_secs_f64()), *ticks);
        if opacity == 0.0 || CURRENT_SCREEN.get() != SCREEN_LOCATION || crate::render::original_look::live() {
            *r = None;
            return;
        }
        if s.trace_game {
            eprintln!("  battle return: the battle's picture {opacity:.3} opaque over the location");
        }
        set_fade(FadePicture::Frame(SharedTexture(battle.0.clone())), opacity);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_battle_fades_out_evenly_in_the_game_s_time() {
        assert_eq!(opacity(0.0, 20), 1.0);
        assert!((opacity(1.0 / 3.0, 20) - 0.5).abs() < 1e-6);
        assert_eq!(opacity(20.0 / 30.0, 20), 0.0);
        assert_eq!(opacity(2.0, 20), 0.0);
    }
}
