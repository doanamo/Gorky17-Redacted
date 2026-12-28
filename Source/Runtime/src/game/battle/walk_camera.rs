//! walk_camera.rs: when the player sends a hero somewhere in a battle, the camera glides to where
//! the hero's walk ends. Off: `--no-walk-camera`.
//!
//! **The original** leaves the camera to the player in the heroes' turn (`edge_scroll_smooth`):
//! a hero sent to the picture's edge walks there, or under the panel, unless the player scrolls.
//! Out of battles its follow keeps the hero the player walks with in the picture; that stays.
//!
//! **Port:** a walk that starts (`hero_walk_to`) gives the camera a goal, the walk's last square
//! in the picture's middle, and each tick (`zoom_step`) a step of the enemies' camera's spring
//! (group_camera.rs) goes there: it starts and stops gently, carries on from the speed the camera
//! already has, and another walk meanwhile only changes the goal. It goes to the end of the walk
//! and not after the hero, so it does not turn with the path.
//!
//! The player and the game come first: once anything else moves the camera (the mouse at the
//! picture's edge, a script, an attack), or a new glide starts (another hero selected), or the
//! heroes' turn ends, the way there is dropped. Only a glide from before the walk gives way to it.

use super::group_camera::{CENTRE_Y, PULL, Place, Spring};
use crate::game::motion::camera::{meant, within};
use bridge::battle::{BATTLE_RUNNING, ENEMY_TURN_RUNNING, Unit};
use bridge::camera::{CAMERA, CAMERA_CENTRE_X, SCRIPT_CAMERA, camera_move_to};
use bridge::program::TICKS;
use std::cell::Cell;

/// The camera is there: nearer than this to the goal, and slower (map pixels, a tick).
const THERE: f64 = 0.5;
const STILL: f64 = 0.1;

/// The camera on its way to a walk's end.
#[derive(Clone, Copy)]
struct Way {
    /// The walk's end on the map.
    end: Place,
    /// None until its first tick.
    spring: Option<Spring>,
}

thread_local! {
    static WAY: Cell<Option<Way>> = const { Cell::new(None) };
    /// The last tick, and where the camera was after it.
    static LAST: Cell<(u32, (i32, i32))> = const { Cell::new((0, (0, 0))) };
}

fn place() -> (i32, i32) {
    (CAMERA.x().get(), CAMERA.y().get())
}

/// A hero walks to the square (x, y).
pub fn walk(hero: Unit, x: i32, y: i32) {
    if !crate::state().walk_camera || BATTLE_RUNNING.get() == 0 || ENEMY_TURN_RUNNING.get() != 0 {
        return;
    }
    let Some(end) = super::enemy_moves::on_map((x, y), super::enemy_moves::side(hero)) else { return };
    if crate::state().log_camera {
        eprintln!("camera: walk to square {x} {y}, map {:.1} {:.1}", end.0, end.1);
    }
    WAY.with(|w| w.set(Some(Way { end, spring: w.get().and_then(|way| way.spring) })));
}

/// The game starts a glide of its own: it takes the camera.
pub fn end() {
    WAY.with(|w| w.set(None));
}

/// Whether the camera is on its way to a walk's end: an older glide leaves it alone.
pub fn goes() -> bool {
    WAY.with(Cell::get).is_some()
}

/// Each tick of the location.
pub fn tick() {
    let (now, at) = (TICKS.get(), place());
    let (tick, last) = LAST.with(Cell::get);
    WAY.with(|w| w.set(w.get().and_then(|way| step(way, at, last, now.wrapping_sub(tick) <= 1))));
    LAST.with(|l| l.set((now, place())));
}

/// Moves the camera from `at` a tick on; None once it is there or something else has it.
/// `last`: where the last tick (`just_now`) left it.
fn step(way: Way, at: (i32, i32), last: (i32, i32), just_now: bool) -> Option<Way> {
    if BATTLE_RUNNING.get() == 0 || ENEMY_TURN_RUNNING.get() != 0 || SCRIPT_CAMERA.get() != 0 {
        return None;
    }
    let mut spring = match way.spring {
        Some(_) if at != last => return None,
        Some(spring) => spring,
        None => {
            let speed = if just_now { ((at.0 - last.0) as f64, (at.1 - last.1) as f64) } else { (0.0, 0.0) };
            Spring { at: (at.0 as f64, at.1 as f64), speed }
        }
    };
    let zoom = (CAMERA.scale().get() as f64).max(0.1);
    let goal = within((way.end.0 - CAMERA_CENTRE_X.get() as f64, way.end.1 - CENTRE_Y), zoom, true);
    spring.step(goal, PULL);
    let there = (spring.at.0 - goal.0).hypot(spring.at.1 - goal.1) < THERE && spring.speed.0.hypot(spring.speed.1) < STILL;
    if there {
        spring.at = goal;
    }
    let to = (spring.at.0 as i32, spring.at.1 as i32);
    camera_move_to::original(CAMERA, to.0, to.1);
    if place() == to {
        meant(spring.at);
    }
    (!there).then_some(Way { spring: Some(spring), ..way })
}
