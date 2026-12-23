//! camera_return.rs: after a cutscene the camera glides back to the hero.
//!
//! A cutscene ends with the scriptlet command `GUI_NORMAL`, which gives the player control again
//! (`return_control`, f_0045a410). That puts the camera on the active hero in one tick
//! (`camera_centre_unit`), often far from where the cutscene left it. From the next tick on the
//! walk's own follow (`camera_follow`) would bring it there anyway, a sixth of the way a tick.
//!
//! **Port:** that one move is left out, and the camera glides there while the follow asks for its
//! steps: a sixth of the way a tick as the follow, but starting from nothing (`Return::step`), and
//! never as far as what the camera's blending takes for a cut (camera.rs, `JUMP`). It ends where
//! the original put the camera; the follow alone would stop up to 5 pixels short, and would run
//! into the map's edge at full speed where it aims past it (a wide frame). When the hero walks
//! off, the follow goes on once the glide is no faster than it. On a dark screen (a cutscene that
//! ends faded out) the camera still jumps. `--no-smooth-camera-return` gives the original's jump.

use bridge::camera::{CUTSCENE_RETURN_CONTROL, Camera};
use crate::game::motion::camera::{meant, within};
use bridge::fades::{FADE_LEVEL, FADE_TARGET};
use bridge::{Flow, caller};
use std::cell::Cell;

/// How much longer each tick's step may be than the last one's, in map pixels,
const RAMP: f64 = 2.0;
/// and the longest one (below camera.rs's `JUMP`).
const LONGEST: f64 = 60.0;

/// The part of the way left that a step is at most, as the follow's.
const PART: f64 = 1.0 / 6.0;
/// The follow's steps are whole pixels, so where it goes is known to less than this.
const FOLLOW_SLACK: f64 = 6.0;
/// How far the camera's whole pixels may lie from where the glide put it (truncated, kept on the
/// map); further, something else moved it.
const OWN: f64 = 2.0;

/// The camera on its way back to the hero.
#[derive(Clone, Copy, Debug)]
struct Return {
    /// Where the original would have put it.
    goal: (f64, f64),
    /// Where it is, between whole pixels, and the last step's length.
    at: (f64, f64),
    speed: f64,
}

fn exact((x, y): (i32, i32)) -> (f64, f64) {
    (x as f64, y as f64)
}

fn near(a: (f64, f64), b: (f64, f64), by: f64) -> bool {
    (a.0 - b.0).abs() < by && (a.1 - b.1).abs() < by
}

impl Return {
    fn new(camera: (i32, i32), goal: (i32, i32)) -> Return {
        Return { goal: exact(goal), at: exact(camera), speed: 0.0 }
    }

    /// The follow moves the camera from `from` to `to` this tick: where it goes instead, and
    /// whether the glide is over. `on_map`: a position kept in the camera's range.
    fn step(&mut self, from: (i32, i32), to: (i32, i32), on_map: impl Fn((f64, f64)) -> (f64, f64)) -> ((i32, i32), bool) {
        // Moved by something else meanwhile (the rest of a DOLLY, edge scrolling): anew from there.
        if !near(self.at, exact(from), OWN) {
            self.at = exact(from);
            self.speed = 0.0;
        }
        // Where the follow leads, from its step; the goal while the hero stands.
        let follows = on_map((from.0 as f64 + (to.0 - from.0) as f64 / PART, from.1 as f64 + (to.1 - from.1) as f64 / PART));
        let goal = on_map(self.goal);
        let stands = near(follows, goal, FOLLOW_SLACK);
        let target = if stands { goal } else { follows };
        let way = (target.0 - self.at.0, target.1 - self.at.1);
        let length = way.0.hypot(way.1);
        self.speed = (self.speed + RAMP).min(LONGEST);
        if length * PART <= self.speed {
            if !stands {
                return (to, true);
            }
            if length < 0.5 {
                self.at = target;
                return ((target.0 as i32, target.1 as i32), true);
            }
            self.speed = length * PART;
        }
        let part = self.speed / length;
        self.at = (self.at.0 + way.0 * part, self.at.1 + way.1 * part);
        ((self.at.0 as i32, self.at.1 as i32), false)
    }
}

thread_local! {
    /// `return_control` runs for a cutscene's end that should glide.
    static ENDING: Cell<bool> = const { Cell::new(false) };
    static RETURN: Cell<Option<Return>> = const { Cell::new(None) };
}

/// Replacement hook for `return_control`: notes that a cutscene ends in the picture.
pub fn return_control() -> Flow {
    let ends = caller() == CUTSCENE_RETURN_CONTROL;
    let dark = FADE_LEVEL.get() != 0.0 || FADE_TARGET.get() != 0.0;
    if !ends || dark || crate::state().camera_return_jumps {
        return Flow::RunOriginal;
    }
    ENDING.with(|e| e.set(true));
    bridge::camera::return_control::original();
    ENDING.with(|e| e.set(false));
    Flow::Done(())
}

/// The game centres the camera on a unit or the party at once, at `goal` (widescreen.rs,
/// `camera_jump`): true if it shall stay where it is, to glide there. Any other such move ends a
/// glide.
pub fn stays(camera: Camera, goal: (i32, i32)) -> bool {
    let ending = ENDING.with(Cell::get);
    RETURN.with(|r| r.set(ending.then(|| Return::new((camera.x().get(), camera.y().get()), goal))));
    ending
}

/// The follow moves the camera to `to` (widescreen.rs, `camera_jump`): where it goes.
pub fn follow(camera: Camera, to: (i32, i32)) -> (i32, i32) {
    let Some(mut back) = RETURN.with(Cell::get) else { return to };
    let zoom = camera.scale().get() as f64;
    let (to, over) = back.step((camera.x().get(), camera.y().get()), to, |at| within(at, zoom, true));
    if (back.at.0 as i32, back.at.1 as i32) == to {
        meant(back.at);
    }
    RETURN.with(|r| r.set((!over).then_some(back)));
    to
}

#[cfg(test)]
mod tests {
    use super::{LONGEST, RAMP, Return};

    const RIGHT: f64 = 1600.0;

    fn on_map((x, y): (f64, f64)) -> (f64, f64) {
        (x.clamp(0.0, RIGHT), y.max(0.0))
    }

    /// The camera's places from `from`, each tick, with the game's follow of a hero at `hero(tick)`.
    fn way(from: (i32, i32), hero: impl Fn(i32) -> (i32, i32)) -> Vec<(i32, i32)> {
        let (mut camera, mut back) = (from, Some(Return::new(from, hero(0))));
        let mut places = vec![from];
        for tick in 0..200 {
            let goal = hero(tick);
            let mut to = (camera.0 + (goal.0 - camera.0) / 6, camera.1 + (goal.1 - camera.1) / 6);
            if let Some(b) = &mut back {
                let (at, over) = b.step(camera, to, on_map);
                to = at;
                if over {
                    back = None;
                }
            }
            let kept = on_map((to.0 as f64, to.1 as f64));
            camera = (kept.0 as i32, kept.1 as i32);
            places.push(camera);
        }
        assert!(back.is_none(), "the glide ends");
        places
    }

    fn check_steps(places: &[(i32, i32)]) {
        let steps: Vec<f64> = places.windows(2).map(|w| ((w[1].0 - w[0].0) as f64).hypot((w[1].1 - w[0].1) as f64)).collect();
        assert!(steps[0] <= RAMP + 1.5, "starts gently: {}", steps[0]);
        for w in steps.windows(2) {
            // Whole pixels: up to a pixel more or less on each axis at both ends.
            assert!(w[1] <= w[0] + RAMP + 3.0 && w[1] <= LONGEST + 1.5, "{w:?}");
            assert!(w[1] >= w[0] * (1.0 - 1.0 / 6.0) - 3.0, "stops gently: {w:?}");
        }
    }

    #[test]
    fn the_way_back_starts_and_stops_gently_at_the_goal() {
        for (from, goal) in [((901, 519), (944, 417)), ((0, 0), (1500, 900)), ((300, 200), (301, 200)), ((50, 50), (50, 50))] {
            let places = way(from, |_| goal);
            check_steps(&places);
            assert_eq!(places.last(), Some(&goal));
        }
    }

    #[test]
    fn a_goal_past_the_map_s_edge_ends_gently_at_the_edge() {
        let places = way((900, 300), |_| (1900, 300));
        check_steps(&places);
        assert_eq!(places.last(), Some(&(RIGHT as i32, 300)));
    }

    #[test]
    fn a_hero_who_walks_off_is_followed() {
        let places = way((500, 500), |tick| (600 + 4 * tick.min(100), 400));
        check_steps(&places);
        let end = places.last().unwrap();
        assert!((end.0 - 1000).abs() < 6 && (end.1 - 400).abs() < 6, "{end:?}");
    }

    #[test]
    fn a_glide_moved_by_something_else_starts_anew() {
        let mut back = Return::new((500, 500), (800, 500));
        let mut camera = (500, 500);
        for _ in 0..8 {
            camera = back.step(camera, (camera.0 + (800 - camera.0) / 6, 500), on_map).0;
        }
        let (to, over) = back.step((300, 500), (383, 500), on_map);
        assert!(!over && to.0 - 300 <= RAMP as i32 + 1, "{to:?}");
    }
}
