//! popup_slide.rs: the battle panel's side popups and the level-up screen slide on a smooth,
//! timed curve, drawn at any frame rate.
//!
//! **The original:** the weapon skills popup (`weapon_skills_update`, f_004af110, on 0x6c5b58;
//! x is the float +0x14) and the character stats popup (`stats_popup_update`, f_004af890, on
//! 0x6c5fd0; x at +4; also the level-up screen) slide only in x, **once per tick**: each update
//! takes the whole-pixel distance `d` from x to its state's target (state +8 / +0x28, the int
//! target x at `table + 8 × state`) and moves `d / 6` (the float at 0x508e38) toward it, or onto
//! it once `d` is below 4: a visible snap at the end of a long, slowing tail. Reaching the target
//! in the closing state (weapon skills 0, stats 9) closes the popup. The stats popup slides only
//! with +0x18 set and not while its counter +0x50 runs (+0x19 set: the level-up's pause). Their
//! draws read x on every drawn frame, so at 60 or 120 frames a second each place also repeats
//! two to four times. The weapon skills update places its weapon list (the object at +0x24,
//! whole pixels at +0x2c/+0x30) 117 (the float at 0x50b644) right of and below the popup.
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

use crate::cpu::{rd32, rd8, wr32, Cpu};
use crate::widescreen::{STATS_POPUP_UPDATE, WEAPON_SKILLS_UPDATE};

/// The current mode (the level-up screen when it is the stats popup).
const MODE: u32 = 0x0065_1cbc;
/// The weapon list's offset from the weapon skills popup's place (float, 117).
const LIST_OFFSET: u32 = 0x0050_b644;
/// A slide's length in updates (30 a second): the original's weapon skills slide in, snap
/// included.
const TICKS: f32 = 22.0;
/// The curve: CSS `cubic-bezier(0.2, 0, 0, 1)`, a short ease-in, then the original's ease-out.
const CURVE: (f64, f64) = (0.2, 0.0);

struct Popup {
    /// The popup object.
    this: u32,
    /// Its x (float).
    x: u32,
    /// Its state (int).
    state: u32,
    /// The states' target places (int x, int y; 8 bytes each).
    table: u32,
    /// The state in which reaching the target closes it, and an open state used instead while
    /// our slide runs.
    closing: u32,
    open: u32,
    /// Its flag in the battle panel (byte): shown.
    flag: u32,
    /// The weapon list's place (two ints; weapon skills only).
    list: Option<u32>,
    update: u32,
}

const POPUPS: [Popup; 2] = [
    Popup {
        this: 0x006c_5b58,
        x: 0x14,
        state: 0x08,
        table: 0x0052_aaa8,
        closing: 0,
        open: 1,
        flag: 0x006c_6249,
        list: Some(0x2c),
        update: WEAPON_SKILLS_UPDATE,
    },
    Popup {
        this: 0x006c_5fd0,
        x: 0x04,
        state: 0x28,
        table: 0x0052_ab40,
        closing: 9,
        open: 10,
        flag: 0x006c_624a,
        list: None,
        update: STATS_POPUP_UPDATE,
    },
];

impl Popup {
    fn shown(&self) -> bool {
        rd8(self.flag) != 0 || rd32(MODE) == self.this
    }

    fn place(&self) -> f32 {
        f32::from_bits(rd32(self.this + self.x))
    }

    fn set_place(&self, x: f32) {
        wr32(self.this + self.x, x.to_bits());
    }

    /// The game's slide runs this update (the weapon skills always; the stats popup with +0x18
    /// set, not paused by +0x50).
    fn slides(&self) -> bool {
        self.update == WEAPON_SKILLS_UPDATE
            || (rd8(self.this + 0x18) != 0 && !(rd8(self.this + 0x19) != 0 && rd32(self.this + 0x50) as i32 > 0))
    }

    fn target_at(&self, state: u32) -> u32 {
        self.table + 8 * state
    }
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
    /// Inside `update`: the hook's next call is the original's (through widescreen.rs).
    static UPDATING: Cell<bool> = const { Cell::new(false) };
}

/// Replacement hook for `weapon_skills_update` and `stats_popup_update` (thiscall, plain `ret`):
/// the original (through widescreen.rs's mouse move) with its slide put on our curve. Returns
/// true when our code did the work.
pub fn update(c: &mut Cpu, function: u32) -> bool {
    if UPDATING.with(Cell::get) || crate::state().original_popup_slide {
        return crate::widescreen::popup_update(c, function);
    }
    let Some(i) = POPUPS.iter().position(|p| p.update == function && p.this == c.ecx) else {
        return crate::widescreen::popup_update(c, function);
    };
    let p = &POPUPS[i];
    let mut tracks = TRACKS.with(Cell::get);
    let t = &mut tracks[i];
    let state = rd32(p.this + p.state);
    let x = p.place();
    // Our slide only where the game's would run (the stats popup's pause, a closed or unknown
    // state left alone).
    let mut put_back = None;
    if p.slides() && state < 16 {
        let target = rd32(p.target_at(state)) as i32 as f32;
        t.slide = next(t.slide, x, target);
        if let Some(mut s) = t.slide {
            s.updates += 1;
            if s.updates as f32 >= TICKS {
                // The last step: the game lands on the target and finishes.
                p.set_place(s.to);
                t.slide = None;
            } else {
                // The game snaps onto the curve's pixel: x on it, the open state's target
                // there, so a closing popup doesn't close yet.
                let pixel = s.at(s.updates as f32).round();
                let open_at = p.target_at(p.open);
                put_back = Some((rd32(open_at), state));
                wr32(open_at, pixel as i32 as u32);
                wr32(p.this + p.state, p.open);
                p.set_place(pixel);
                s.left = pixel;
                t.slide = Some(s);
            }
        }
    } else {
        t.slide = None;
    }
    TRACKS.with(|c| c.set(tracks));
    UPDATING.with(|u| u.set(true));
    if !crate::widescreen::popup_update(c, function) {
        c.eax = crate::call_guest(c, function, &[]);
        c.esp += 4; // only the return address
    }
    UPDATING.with(|u| u.set(false));
    if let Some((target, state)) = put_back {
        wr32(p.target_at(p.open), target);
        // The game changed the state itself (a close started): its own, else the real one back.
        if rd32(p.this + p.state) == p.open {
            wr32(p.this + p.state, state);
        }
    }
    true
}

/// Before the location's drawing (camera.rs): each sliding popup on its curve at the updates so
/// far plus the game's fraction of a tick.
pub fn before_draw(fraction: f32) {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
    let mut tracks = TRACKS.with(Cell::get);
    for (p, t) in POPUPS.iter().zip(&mut tracks) {
        t.shown = None;
        t.list = None;
        let Some(s) = t.slide else { continue };
        let now = p.place();
        if !p.shown() || now != s.left {
            continue;
        }
        let at = s.at(s.updates as f32 + f);
        p.set_place(at);
        t.shown = Some(at);
        if crate::state().log_camera {
            eprintln!("gorky17: popup: {:#x} update {} place {now:.1} drawn {at:.1}", p.this, s.updates);
        }
        if let Some(list) = p.list {
            let y = f32::from_bits(rd32(p.this + p.x + 4));
            let offset = f32::from_bits(rd32(LIST_OFFSET));
            let tick_list = (rd32(p.this + list) as i32, rd32(p.this + list + 4) as i32);
            if tick_list == list_place((now, y), offset) {
                let drawn = list_place((at, y), offset);
                wr32(p.this + list, drawn.0 as u32);
                wr32(p.this + list + 4, drawn.1 as u32);
                t.list = Some((drawn, tick_list));
            }
        }
    }
    TRACKS.with(|c| c.set(tracks));
}

/// After the drawing: the tick's places back (a place the drawing changed itself is kept).
pub fn after_draw() {
    let mut tracks = TRACKS.with(Cell::get);
    for (p, t) in POPUPS.iter().zip(&mut tracks) {
        if let Some(((drawn, tick_list), list)) = t.list.take().zip(p.list) {
            if (rd32(p.this + list) as i32, rd32(p.this + list + 4) as i32) == drawn {
                wr32(p.this + list, tick_list.0 as u32);
                wr32(p.this + list + 4, tick_list.1 as u32);
            }
        }
        let (Some(shown), Some(s)) = (t.shown.take(), t.slide) else { continue };
        if p.place() == shown {
            p.set_place(s.left);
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
