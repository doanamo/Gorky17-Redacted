//! critical_hit_camera.rs: a critical hit near the map's edge is shown as near the middle of the
//! picture as the map allows. Off: `--no-fix-critical-hit-camera`.
//!
//! **The original** (`Runtime/Motion.md`, "The zoom"): the attack's DOLLY takes half its zoom's
//! time. Every step is clamped to the range the camera may be in at the zoom of that tick, and
//! the range grows with the zoom. So a goal near the map's edge is cut to the range at half the
//! zoom, and the camera stays there while the zoom goes on and the range opens.
//!
//! **The hook** (`zoom_step`): in a battle, a DOLLY that reached its end before the zoom did stays
//! on, at its goal, until the zoom is there too, so each tick puts the camera as near the goal as
//! that tick's zoom allows. The picture's way (motion/camera.rs, `dolly_end`) leads to the same place.

use bridge::Flow;
use bridge::battle::BATTLE_RUNNING;
use bridge::camera::{self, CAMERA_DOLLY, CAMERA_DOLLY_ON, ZOOM, ZOOM_TARGET, dolly_moves};
use std::cell::Cell;

thread_local! {
    /// Whether a finished DOLLY is kept on for the zoom.
    static KEPT: Cell<bool> = const { Cell::new(false) };
}

/// Whether a DOLLY goes on to its goal until the zoom has ended.
pub fn follows_zoom() -> bool {
    crate::state().critical_hit_camera && BATTLE_RUNNING.get() != 0
}

/// Replacement hook for `zoom_step`, which also moves the camera to a hero's walk's end
/// (walk_camera.rs).
pub fn zoom_step() -> Flow {
    zoom();
    super::walk_camera::tick();
    Flow::Done(())
}

fn zoom() {
    let runs = dolly_moves();
    // The attack gave the camera back first: without this the next one would start with a jump
    // to the old goal.
    if KEPT.take() && !runs && CAMERA_DOLLY.progress().get() >= 1.0 {
        CAMERA_DOLLY_ON.set(0);
    }
    camera::zoom_step::original();
    if follows_zoom() && runs && !dolly_moves() && ZOOM.get() != ZOOM_TARGET.get() {
        CAMERA_DOLLY_ON.set(1);
        KEPT.set(true);
    }
}
