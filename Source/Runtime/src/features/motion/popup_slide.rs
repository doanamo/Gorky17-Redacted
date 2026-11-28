//! popup_slide.rs: the battle panel's side popups and the level-up screen slide on a smooth,
//! timed curve, drawn at any frame rate.
//!
//! **The original:** the weapon skills popup (`weapon_skills_update`, f_004af110) and the
//! character stats popup (`stats_popup_update`, f_004af890; also the level-up screen) slide only
//! in x, **once per tick**: each update takes the whole-pixel distance `d` from x to its state's
//! target x (a table of places per state) and moves `d / 6` toward it, or onto it once `d` is
//! below 4: a visible snap at the end of a long, slowing tail. Reaching the target in the
//! closing state (weapon skills 0, stats 9) closes the popup. The stats popup slides only with
//! its sliding flag set and not while the level-up's pause counts. Their draws read x on every
//! drawn frame, so at 60 or 120 frames a second each place also repeats two to four times. The
//! weapon skills update places its weapon list (whole pixels) 117 right of and below the popup.
//!
//! **How:** a slide starts when the target changes or the game moves x itself (an opening puts
//! it at x -150 or 700), from x to the target, and runs `TICKS` updates on a curve shaped like
//! the original's (most of the way in the first third, then a long slowing tail) but starting
//! gently over about two ticks and coming to a stop on the target with no snap. Each update the game's
//! own slide is made to land on the curve's whole pixel: its state is the open one (so it can't
//! close early) with that pixel as the target, so it snaps there, and places the list and tests
//! the mouse from there; afterwards the state and the target are put back. On the last update x
//! is the real target and the game finishes (closing if it was closing). Each drawing puts x on
//! the curve at the updates so far plus the game's fraction of a tick (the list moved with it)
//! and the tick's place back afterwards. `level_up_draw` (widescreen.rs) moves the level-up
//! screen from that place.
//! `--original-popup-slide` turns this off (the original).

use std::cell::Cell;

use bridge::battle::CURRENT_MODE;
use bridge::panel::{
    PopupPlaces, STATS_OPEN, STATS_OPEN_STATE, STATS_PLACES, STATS_POPUP, StatsPopup, WEAPON_LIST_OFFSET, WEAPON_SKILLS,
    WEAPON_SKILLS_OPEN, WEAPON_SKILLS_OPEN_STATE, WEAPON_SKILLS_PLACES, WeaponSkillsPopup, stats_popup_update, weapon_skills_update,
};
use bridge::{Flow, Function, Var};

/// A slide's length in updates (30 a second): the original's weapon skills slide in, snap
/// included.
const TICKS: f32 = 22.0;
/// The curve: CSS `cubic-bezier(0.2, 0, 0, 1)`, a short ease-in, then the original's ease-out.
const CURVE: (f64, f64) = (0.2, 0.0);
/// States below this have a target place (a closed or unknown state is left alone).
const STATES: u32 = 16;

/// The two popups.
#[derive(Clone, Copy, PartialEq)]
enum Popup {
    WeaponSkills,
    Stats,
}

const POPUPS: [Popup; 2] = [Popup::WeaponSkills, Popup::Stats];

impl Popup {
    fn index(self) -> usize {
        self as usize
    }
    /// The same popup for widescreen.rs.
    fn wide(self) -> crate::features::widescreen::Popup {
        match self {
            Popup::WeaponSkills => crate::features::widescreen::Popup::WeaponSkills,
            Popup::Stats => crate::features::widescreen::Popup::Stats,
        }
    }
    fn function(self) -> Function {
        match self {
            Popup::WeaponSkills => weapon_skills_update::FUNCTION,
            Popup::Stats => stats_popup_update::FUNCTION,
        }
    }
    /// Its update's own code.
    fn original(self) -> u32 {
        match self {
            Popup::WeaponSkills => weapon_skills_update::original(WEAPON_SKILLS),
            Popup::Stats => stats_popup_update::original(STATS_POPUP),
        }
    }
    fn x(self) -> Var<f32> {
        match self {
            Popup::WeaponSkills => WEAPON_SKILLS.x(),
            Popup::Stats => STATS_POPUP.x(),
        }
    }
    fn y(self) -> Var<f32> {
        match self {
            Popup::WeaponSkills => WEAPON_SKILLS.y(),
            Popup::Stats => STATS_POPUP.y(),
        }
    }
    fn state(self) -> Var<u32> {
        match self {
            Popup::WeaponSkills => WEAPON_SKILLS.state(),
            Popup::Stats => STATS_POPUP.state(),
        }
    }
    fn places(self) -> PopupPlaces {
        match self {
            Popup::WeaponSkills => WEAPON_SKILLS_PLACES,
            Popup::Stats => STATS_PLACES,
        }
    }
    /// An open state, used instead of the current one while our slide runs (so reaching the
    /// curve's pixel can't close the popup early).
    fn open(self) -> u32 {
        match self {
            Popup::WeaponSkills => WEAPON_SKILLS_OPEN_STATE,
            Popup::Stats => STATS_OPEN_STATE,
        }
    }
    /// The weapon list's place (weapon skills only).
    fn list(self) -> Option<(Var<i32>, Var<i32>)> {
        match self {
            Popup::WeaponSkills => Some((WEAPON_SKILLS.list_x(), WEAPON_SKILLS.list_y())),
            Popup::Stats => None,
        }
    }
    fn shown(self) -> bool {
        match self {
            Popup::WeaponSkills => WEAPON_SKILLS_OPEN.get(),
            Popup::Stats => STATS_OPEN.get() || CURRENT_MODE.get() == Some(STATS_POPUP.mode()),
        }
    }
    /// The game's slide runs this update (the weapon skills always; the stats popup while it
    /// slides, not in the level-up's pause).
    fn slides(self) -> bool {
        match self {
            Popup::WeaponSkills => true,
            Popup::Stats => STATS_POPUP.sliding().get() && !(STATS_POPUP.pausing().get() && STATS_POPUP.pause().get() > 0),
        }
    }
    fn target_x(self, state: u32) -> Var<i32> {
        self.places().state(state).x()
    }
}

/// Where the weapon skills update puts the list for a popup place: `_ftol` (truncation) of the
/// place plus the offset, added as the x87 does (exact here in f64).
fn list_place((x, y): (f32, f32), offset: f32) -> (i32, i32) {
    ((x as f64 + offset as f64) as i32, (y as f64 + offset as f64) as i32)
}

#[derive(Clone, Copy, Default)]
struct Track {
    slide: Option<Slide>,
    /// What the drawing in progress shows, and the list's place written with the tick's.
    shown: Option<f32>,
    list: Option<((i32, i32), (i32, i32))>,
}

thread_local! {
    static TRACKS: Cell<[Track; 2]> = Cell::new([Track::default(); 2]);
}

/// The curve at `p` (0 to 1 of the slide's time): 0 at the start, 1 at the end, with no speed
/// at either end. A cubic Bézier from (0, 0) to (1, 1) with control points (x1, 0) and (0, 1),
/// its time solved by bisection (x rises with t).
fn ease(p: f32) -> f32 {
    if !(p > 0.0) {
        return 0.0;
    } else if p >= 1.0 {
        return 1.0;
    }
    let p = p as f64;
    let (x1, y1) = CURVE;
    let bezier = |t: f64, a: f64, b: f64| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let t = (lo + hi) / 2.0;
        if bezier(t, x1, 0.0) < p {
            lo = t;
        } else {
            hi = t;
        }
    }
    bezier((lo + hi) / 2.0, y1, 1.0) as f32
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Slide {
    from: f32,
    to: f32,
    /// Updates run since the start.
    updates: u32,
    /// x as the last update left it (the game moving it otherwise starts a new slide).
    left: f32,
}

impl Slide {
    /// x after `progress` updates (fractional while drawing).
    fn at(&self, progress: f32) -> f32 {
        self.from + (self.to - self.from) * ease(progress / TICKS)
    }
}

/// The slide for an update finding the popup at `x` with `target`: the running one when nothing
/// changed it, a new one from `x` otherwise, None on the target.
fn next(slide: Option<Slide>, x: f32, target: f32) -> Option<Slide> {
    match slide {
        Some(s) if s.to == target && s.left == x => Some(s),
        _ if x == target => None,
        _ => Some(Slide { from: x, to: target, updates: 0, left: x }),
    }
}

/// Runs a popup's update: through widescreen.rs's mouse move when it moves the mouse, else the
/// update's own code.
fn run_update(p: Popup) -> u32 {
    crate::features::widescreen::popup_update_with(p.wide(), || p.original()).unwrap_or_else(|| p.original())
}

/// Hook on `weapon_skills_update`.
pub fn update_weapon_skills(this: WeaponSkillsPopup) -> Flow<u32> {
    update(Popup::WeaponSkills, this == WEAPON_SKILLS)
}

/// Hook on `stats_popup_update`.
pub fn update_stats(this: StatsPopup) -> Flow<u32> {
    update(Popup::Stats, this == STATS_POPUP)
}

/// A popup's update (`ours`: on the panel's own popup object): the original (through
/// widescreen.rs's mouse move) with its slide put on our curve.
fn update(p: Popup, ours: bool) -> Flow<u32> {
    if !ours {
        return Flow::RunOriginal;
    }
    if crate::state().original_popup_slide {
        return match crate::features::widescreen::popup_update_with(p.wide(), || p.original()) {
            Some(result) => Flow::Done(result),
            None => Flow::RunOriginal,
        };
    }
    let mut tracks = TRACKS.with(Cell::get);
    let t = &mut tracks[p.index()];
    let state = p.state().get();
    let x = p.x().get();
    // Our slide only where the game's would run (the stats popup's pause, a closed or unknown
    // state left alone).
    let mut put_back = None;
    if p.slides() && state < STATES {
        let target = p.target_x(state).get() as f32;
        t.slide = next(t.slide, x, target);
        if let Some(mut s) = t.slide {
            s.updates += 1;
            if s.updates as f32 >= TICKS {
                // The last step: the game lands on the target and finishes.
                p.x().set(s.to);
                t.slide = None;
            } else {
                // The game snaps onto the curve's pixel: x on it, the open state's target
                // there, so a closing popup doesn't close yet.
                let pixel = s.at(s.updates as f32).round();
                let open_at = p.target_x(p.open());
                put_back = Some((open_at.get(), state));
                open_at.set(pixel as i32);
                p.state().set(p.open());
                p.x().set(pixel);
                s.left = pixel;
                t.slide = Some(s);
            }
        }
    } else {
        t.slide = None;
    }
    TRACKS.with(|c| c.set(tracks));
    let result = run_update(p);
    if let Some((target, state)) = put_back {
        p.target_x(p.open()).set(target);
        // The game changed the state itself (a close started): its own, else the real one back.
        if p.state().get() == p.open() {
            p.state().set(state);
        }
    }
    Flow::Done(result)
}

/// Before the location's drawing (camera.rs): each sliding popup on its curve at the updates so
/// far plus the game's fraction of a tick.
pub fn before_draw(fraction: f32) {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
    let mut tracks = TRACKS.with(Cell::get);
    for (&p, t) in POPUPS.iter().zip(&mut tracks) {
        t.shown = None;
        t.list = None;
        let Some(s) = t.slide else { continue };
        let now = p.x().get();
        if !p.shown() || now != s.left {
            continue;
        }
        let at = s.at(s.updates as f32 + f);
        p.x().set(at);
        t.shown = Some(at);
        if crate::state().log_camera {
            eprintln!("gorky17: popup: {} update {} place {now:.1} drawn {at:.1}", p.function().name(), s.updates);
        }
        if let Some((list_x, list_y)) = p.list() {
            let y = p.y().get();
            let offset = WEAPON_LIST_OFFSET.get();
            let tick_list = (list_x.get(), list_y.get());
            if tick_list == list_place((now, y), offset) {
                let drawn = list_place((at, y), offset);
                list_x.set(drawn.0);
                list_y.set(drawn.1);
                t.list = Some((drawn, tick_list));
            }
        }
    }
    TRACKS.with(|c| c.set(tracks));
}

/// After the drawing: the tick's places back (a place the drawing changed itself is kept).
pub fn after_draw() {
    let mut tracks = TRACKS.with(Cell::get);
    for (&p, t) in POPUPS.iter().zip(&mut tracks) {
        if let Some(((drawn, tick_list), (list_x, list_y))) = t.list.take().zip(p.list())
            && (list_x.get(), list_y.get()) == drawn
        {
            list_x.set(tick_list.0);
            list_y.set(tick_list.1);
        }
        let (Some(shown), Some(s)) = (t.shown.take(), t.slide) else { continue };
        if p.x().get() == shown {
            p.x().set(s.left);
        }
    }
    TRACKS.with(|c| c.set(tracks));
}

#[cfg(test)]
mod tests {
    use super::{ease, list_place, next, Slide, TICKS};

    #[test]
    fn slide_eases_onto_the_target_without_a_snap() {
        let s = next(None, -150.0, 5.0).unwrap();
        assert_eq!(s.at(0.0), -150.0);
        assert_eq!(s.at(TICKS), 5.0);
        let steps: Vec<f32> = (1..=TICKS as u32).map(|n| s.at(n as f32) - s.at(n as f32 - 1.0)).collect();
        // Speeding up at first (gentle start), then ever smaller steps, the last one under half
        // a pixel (no snap).
        let fastest = steps.iter().cloned().fold(0.0, f32::max);
        let top = steps.iter().position(|&v| v == fastest).unwrap();
        assert!(top >= 1 && top <= 3, "fastest step {top}");
        assert!(steps[..=top].windows(2).all(|w| w[1] > w[0]));
        assert!(steps[top..].windows(2).all(|w| w[1] <= w[0] && w[1] >= 0.0));
        assert!(steps[steps.len() - 1] < 0.5, "last step {}", steps[steps.len() - 1]);
        assert_eq!(ease(-1.0), 0.0);
        assert_eq!(ease(2.0), 1.0);
        // Most of the way in the first third, as the original.
        assert!(ease(1.0 / 3.0) > 0.7);
    }

    #[test]
    fn a_new_target_or_a_moved_place_starts_again() {
        let s = Slide { from: 700.0, to: 450.0, updates: 3, left: 600.0 };
        assert_eq!(next(Some(s), 600.0, 450.0), Some(s));
        // Closing: back toward the edge, from where it is.
        assert_eq!(next(Some(s), 600.0, 700.0), Some(Slide { from: 600.0, to: 700.0, updates: 0, left: 600.0 }));
        // Opened again: the game put it at its start.
        assert_eq!(next(Some(s), 700.0, 450.0).unwrap().updates, 0);
        assert_eq!(next(Some(s), 450.0, 450.0), None);
    }

    #[test]
    fn list_place_truncates_as_ftol() {
        assert_eq!(list_place((15.0, 50.0), 117.0), (132, 167));
        assert_eq!(list_place((-149.5, 50.9), 117.0), (-32, 167));
        assert_eq!(list_place((-117.5, 0.0), 117.0), (0, 117));
    }
}
