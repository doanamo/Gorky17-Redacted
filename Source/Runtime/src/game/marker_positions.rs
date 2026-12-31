//! marker_positions.rs: the markers on places to examine or use, and on exits, show again in
//! locations that come back from a save.
//!
//! **The original:** an active area shows its marker while a hero stands near its point, which its
//! setup (`active_area_init`, f_004bd360) takes from the area's region. The point is not among
//! what a save keeps, and an object made from a save is never set up: only its refresh
//! (`active_area_refresh`, f_004bd4f0) runs, which finds the region again and leaves the point as
//! the memory happened to be. So in the locations visited before the save the markers are
//! missing, or by chance right where the memory held the same area before.
//!
//! **How:** after the refresh, the point is taken from the region again, as the setup does. The
//! regions come from the game's files, so saves made without the fix are right too.
//! Each point put right is logged. `--no-fix-marker-positions` turns this off (the original).

use bridge::Flow;
use bridge::location::{ActiveArea, active_area_refresh};

/// Hook on `active_area_refresh`: the area's point is its region's afterwards.
pub fn refresh(area: ActiveArea) -> Flow {
    active_area_refresh::original(area);
    if crate::state().fix_marker_positions
        && let Some(region) = area.region().get()
    {
        let (is, right) = ((area.x().get(), area.y().get()), (region.point_x().get(), region.point_y().get()));
        if is != right {
            area.x().set(right.0);
            area.y().set(right.1);
            eprintln!("gorky17: marker positions: {} at {right:?}, was {is:?}", region.name_text());
        }
    }
    Flow::Done(())
}
