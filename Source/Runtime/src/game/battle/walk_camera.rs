//! walk_camera.rs: the camera in the heroes' turn of a battle goes only as far as it must. When the
//! player sends a hero somewhere that is not well inside the picture, it glides halfway to where the
//! hero's walk ends (off: `--no-walk-camera`); when a hero is selected who is not wholly visible, it
//! does the same for the place the hero stands on (off: `--no-select-camera`).
//!
//! **The original** leaves the camera to the player in the heroes' turn (`edge_scroll_smooth`):
//! a hero sent to the picture's edge walks there, or under the panel, unless the player scrolls.
//! Out of battles its follow keeps the hero the player walks with in the picture; that stays.
//! A hero selected, by the player or by the game (as the turn starts), it always brings to the
//! picture's middle, with a glide of half a second.
//!
//! **Port:** a walk that starts (`hero_walk_to`) and ends outside the picture's middle part
//! (`MIDDLE`) gives the camera a goal, halfway to the place that would show the walk's last square
//! in the picture's middle: the player sees what is around there and keeps much of the view before.
//! When half the way would leave the square outside the middle part, the camera goes just as far as
//! brings it in (`shown_from`). Where the map ends and the camera can't go nearer, it stays.
//!
//! Each tick (`zoom_step`) a step of the enemies' camera's spring (group_camera.rs) goes to the
//! goal: it starts and stops gently, carries on from the speed the camera already has, and another
//! walk meanwhile only changes the goal. It goes by the end of the walk and not after the hero, so
//! it does not turn with the path.
//!
//! For a hero selected the camera stays also when the hero stands near the picture's edge, as long
//! as nothing of the hero or the square is cut off or under the panel (`Part::whole`): a walk's end
//! needs room around it, as the hero acts there next, but a hero selected only has to be seen, and
//! most often walks away. Otherwise the game's glide goes to the place the walk's rule gives
//! (`select`).
//!
//! The picture judged is the one the camera is on its way to, when it moves: for a walk, or by the
//! glide to a hero just selected. That way goes on when the camera needn't move for the next one.
//!
//! The player and the game come first: once anything else moves the camera (the mouse at the
//! picture's edge, a script, an attack), or a new glide starts (another hero selected), or the
//! heroes' turn ends, the way there is dropped. Only a glide from before the walk gives way to it.

use super::group_camera::{CENTRE_Y, PULL, Place, Spring};
use crate::game::motion::camera::{meant, within};
use crate::game::widescreen::{HEIGHT, below_map_exact, panel_top};
use bridge::battle::{BATTLE_RUNNING, ENEMY_TURN_RUNNING, Unit};
use bridge::camera::{CAMERA, CAMERA_BELOW_MAP_ON, CAMERA_CENTRE_X, CameraGlide, SCRIPT_CAMERA, camera_move_to};
use bridge::heroes::ACTIVE_HERO;
use bridge::program::TICKS;
use std::cell::Cell;

/// The part of the picture above the panel, around its middle, in which a walk may end without the
/// camera moving; the hero must stand in it whole, so many map pixels tall.
const MIDDLE: f64 = 0.8;
const HERO: f64 = 80.0;
/// What a hero selected takes up around the point between the feet, with the square's marks (map
/// pixels): to each side, and below.
const HERO_SIDE: f64 = 30.0;
const HERO_BELOW: f64 = 20.0;
/// So little outside that part (map pixels) still counts as in it: the camera stops on whole pixels,
/// and a hero it brought just inside must not move it again.
const SLACK: f64 = 2.0;
/// The camera is there: nearer than this to the goal, and slower (map pixels, a tick).
const THERE: f64 = 0.5;
const STILL: f64 = 0.1;

/// The camera on its way for a walk.
#[derive(Clone, Copy)]
struct Way {
    /// The place on the map that comes to the picture's middle.
    look: Place,
    /// None until its first tick.
    spring: Option<Spring>,
}

thread_local! {
    static WAY: Cell<Option<Way>> = const { Cell::new(None) };
    /// The last tick, and where the camera was after it.
    static LAST: Cell<(u32, (i32, i32))> = const { Cell::new((0, (0, 0))) };
    /// The game's glide: the last tick it was seen in, and the camera's place it goes to.
    static GLIDE: Cell<Option<(CameraGlide, u32, Place)>> = const { Cell::new(None) };
}

fn place() -> (i32, i32) {
    (CAMERA.x().get(), CAMERA.y().get())
}

fn zoom() -> f64 {
    (CAMERA.scale().get() as f64).max(0.1)
}

/// The camera's place with `look` on the map in the picture's middle, as near as the map allows.
fn goal(look: Place) -> Place {
    within((look.0 - CAMERA_CENTRE_X.get() as f64, look.1 - CENTRE_Y), zoom(), true)
}

/// Where the camera stays if nothing else happens: where it is going, or where it is.
fn heads_to() -> Place {
    if let Some(way) = WAY.with(Cell::get) {
        return goal(way.look);
    }
    match gliding() {
        Some((_, to)) => within(to, zoom(), true),
        None => (CAMERA.x().get() as f64, CAMERA.y().get() as f64),
    }
}

/// The game's glide that has the camera now, and the camera's place it goes to.
fn gliding() -> Option<(CameraGlide, Place)> {
    let (glide, tick, to) = GLIDE.with(Cell::get)?;
    (!goes() && TICKS.get().wrapping_sub(tick) <= 1).then_some((glide, to))
}

/// The least and the greatest camera place, sideways and up and down.
type Range = [(f64, f64); 2];

/// A part of the frame a hero's feet may be in: so far to each side of the middle, and between two
/// rows.
#[derive(Clone, Copy)]
struct Part {
    side: f64,
    rows: (f64, f64),
}

impl Part {
    /// The `MIDDLE` part, with the hero whole in it: `centre` is the frame's middle, and `rows` how
    /// many of the frame's rows the panel's low bar leaves free.
    fn middle(centre: Place, rows: f64, zoom: f64) -> Part {
        let edge = rows * (1.0 - MIDDLE) / 2.0;
        Part { side: centre.0 * MIDDLE, rows: (edge + HERO * zoom, rows - edge) }
    }

    /// Wherever the hero is wholly visible, above the row `free` where the panel's tallest parts
    /// start.
    fn whole(centre: Place, free: f64, zoom: f64) -> Part {
        Part { side: centre.0 - HERO_SIDE * zoom, rows: (HERO * zoom, free - HERO_BELOW * zoom) }
    }

    /// What is in both.
    fn and(self, other: Part) -> Part {
        Part { side: self.side.min(other.side), rows: (self.rows.0.max(other.rows.0), self.rows.1.min(other.rows.1)) }
    }

    /// The camera's places that show `end` on the map in this part; the zoom keeps the frame's
    /// middle, `centre`, in place.
    fn shown_from(self, end: Place, centre: Place, zoom: f64) -> Range {
        let side = self.side / zoom;
        let row = |feet: f64| end.1 - centre.1 - (feet - centre.1) / zoom;
        [(end.0 - centre.0 - side, end.0 - centre.0 + side), (row(self.rows.1), row(self.rows.0))]
    }
}

/// Where the camera goes from `at` for a point (a walk's end, a hero) that is in the picture's
/// middle from `end`: half the way, or as far as brings it into the `shown` range. None: it stays,
/// as it is in the range `kept` already or the map ends there (`nearest`: the place nearest to
/// `end` on the map).
fn halfway(at: Place, end: Place, nearest: Place, kept: Range, shown: Range) -> Option<Place> {
    let stays = |at: f64, nearest: f64, (least, most): (f64, f64)| {
        (least - at < SLACK && at - most < SLACK) || (nearest - at).abs() < 1.0
    };
    if stays(at.0, nearest.0, kept[0]) && stays(at.1, nearest.1, kept[1]) {
        return None;
    }
    let to = |at: f64, end: f64, (least, most): (f64, f64)| ((at + end) / 2.0).max(least).min(most);
    Some((to(at.0, end.0, shown[0]), to(at.1, end.1, shown[1])))
}

/// Where the camera goes for a hero at `end` on the map, or None: it stays (`halfway`), for a hero
/// `selected` wherever the hero is wholly visible.
fn way_to(end: Place, selected: bool) -> Option<Place> {
    let (under, free) = if CAMERA_BELOW_MAP_ON.get() { (below_map_exact(), panel_top()) } else { (0.0, HEIGHT as f64) };
    let (centre, zoom) = ((CAMERA_CENTRE_X.get() as f64, HEIGHT as f64 / 2.0), zoom());
    let middle = Part::middle(centre, HEIGHT as f64 - under, zoom);
    let (kept, to) = if selected {
        let whole = Part::whole(centre, free, zoom);
        (whole, middle.and(whole))
    } else {
        (middle, middle)
    };
    let from = |part: Part| part.shown_from(end, centre, zoom);
    halfway(heads_to(), (end.0 - centre.0, end.1 - CENTRE_Y), goal(end), from(kept), from(to))
}

/// For the camera log: what `way_to` says.
fn told(to: Option<Place>) -> String {
    to.map_or("in view already".to_string(), |to| format!("camera to {:.1} {:.1}", to.0, to.1))
}

/// A hero walks to the square (x, y).
pub fn walk(hero: Unit, x: i32, y: i32) {
    if !crate::state().walk_camera || BATTLE_RUNNING.get() == 0 || ENEMY_TURN_RUNNING.get() != 0 {
        return;
    }
    let Some(end) = super::enemy_moves::on_map((x, y), super::enemy_moves::side(hero)) else { return };
    let to = way_to(end, false);
    if crate::state().log_camera {
        eprintln!("camera: walk to square {x} {y}, map {:.1} {:.1}, {}", end.0, end.1, told(to));
    }
    if let Some(to) = to {
        let look = (to.0 + CAMERA_CENTRE_X.get() as f64, to.1 + CENTRE_Y);
        WAY.with(|w| w.set(Some(Way { look, spring: w.get().and_then(|way| way.spring) })));
    }
}

/// What becomes of the glide the game makes to the hero just selected.
pub enum Glide {
    /// It goes to this place of the camera.
    To((i32, i32)),
    /// It takes over from this one under way, which already goes where the hero is in view.
    Continues(CameraGlide),
    /// None is needed.
    Stays,
}

/// The game is about to glide to the active hero, just selected, with the camera's place `centred`
/// as its goal.
pub fn select(centred: (i32, i32)) -> Glide {
    if !crate::state().select_camera || BATTLE_RUNNING.get() == 0 || ENEMY_TURN_RUNNING.get() != 0 {
        return Glide::To(centred);
    }
    let Some(hero) = ACTIVE_HERO.get().map(|hero| hero.as_unit().character()) else { return Glide::To(centred) };
    // One that still walks: where it will stand.
    let Some((x, y)) = hero.walk_goal().or_else(|| hero.map_point()) else { return Glide::To(centred) };
    let to = way_to((x as f64, y as f64), true);
    if crate::state().log_camera {
        let (at, zoom, half) = (heads_to(), zoom(), HEIGHT as f64 / 2.0);
        let row = half + (y as f64 - at.1 - half) * zoom;
        let column = CAMERA_CENTRE_X.get() as f64 + (x as f64 - at.0 - CAMERA_CENTRE_X.get() as f64) * zoom;
        eprintln!(
            "camera: hero selected, map {x} {y}, in the picture {column:.0} {row:.0} (panel from {:.0}), {}, centred {} {}",
            panel_top(), told(to), centred.0, centred.1
        );
    }
    match (to, gliding()) {
        (Some(to), _) => {
            let to = within(to, zoom(), true);
            Glide::To((to.0.round() as i32, to.1.round() as i32))
        }
        (None, Some((glide, _))) => Glide::Continues(glide),
        (None, None) => Glide::Stays,
    }
}

/// The game starts a glide of its own to the camera's place `to`: it takes the camera.
pub fn glide_starts(glide: CameraGlide, to: Place) {
    WAY.with(|w| w.set(None));
    glides(glide, Some(to));
}

/// The game's glide goes to the camera's place `to`, or (None) is there.
pub fn glides(glide: CameraGlide, to: Option<Place>) {
    GLIDE.with(|g| g.set(to.map(|to| (glide, TICKS.get(), to))));
}

/// Whether the camera is on its way for a walk: an older glide leaves it alone.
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
    let goal = goal(way.look);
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

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Place = (1000.0, 500.0);
    const CENTRE: Place = (320.0, 240.0);

    fn shown(end: Place, zoom: f64) -> Range {
        Part::middle(CENTRE, 430.0, zoom).shown_from(end, CENTRE, zoom)
    }

    /// How far the camera goes from `AT` for a walk's end at this place of the 640 frame, on a map
    /// without ends.
    fn way(x: f64, y: f64, zoom: f64) -> Option<Place> {
        let end = (AT.0 + x, AT.1 + y);
        let middle = (end.0 - 320.0, end.1 - CENTRE_Y);
        halfway(AT, middle, middle, shown(end, zoom), shown(end, zoom)).map(|to| (to.0 - AT.0, to.1 - AT.1))
    }

    fn stays(x: f64, y: f64, zoom: f64) -> bool {
        way(x, y, zoom).is_none()
    }

    #[test]
    fn it_stays_for_a_walk_that_ends_in_the_middle() {
        for (x, y) in [(320.0, CENTRE_Y), (65.0, CENTRE_Y), (575.0, CENTRE_Y), (320.0, 124.0), (320.0, 386.0)] {
            assert!(stays(x, y, 1.0), "{x} {y}");
        }
    }

    #[test]
    fn it_goes_for_one_near_the_edges_or_the_panel() {
        for (x, y) in [(60.0, CENTRE_Y), (580.0, CENTRE_Y), (320.0, 119.0), (320.0, 391.0), (700.0, CENTRE_Y)] {
            assert!(!stays(x, y, 1.0), "{x} {y}");
        }
    }

    #[test]
    fn a_zoomed_picture_shows_less_around_its_middle() {
        assert!(stays(320.0 + 200.0, CENTRE_Y, 1.25) && !stays(320.0 + 210.0, CENTRE_Y, 1.25));
        assert!(stays(320.0, 355.0, 1.25) && !stays(320.0, 360.0, 1.25));
    }
    #[test]
    fn it_goes_half_the_way_to_one_near_the_edge() {
        assert_eq!(way(620.0, CENTRE_Y, 1.0), Some((150.0, 0.0)));
        assert_eq!(way(320.0, CENTRE_Y + 160.0, 1.0), Some((0.0, 80.0)));
    }

    #[test]
    fn it_brings_one_far_outside_into_the_middle_part() {
        assert_eq!(way(1320.0, CENTRE_Y, 1.0), Some((1000.0 - 256.0, 0.0)));
    }

    #[test]
    fn it_stays_for_one_it_brought_in() {
        let end = (AT.0 + 1320.3, AT.1 + 700.6);
        let (middle, shown) = ((end.0 - 320.0, end.1 - CENTRE_Y), shown(end, 1.0));
        let to = halfway(AT, middle, middle, shown, shown).unwrap();
        for there in [(to.0.floor(), to.1.floor()), (to.0.ceil(), to.1.ceil())] {
            assert_eq!(halfway(there, middle, middle, shown, shown), None);
        }
    }

    #[test]
    fn it_stays_for_a_hero_selected_who_is_wholly_visible() {
        let stays = |x: f64, y: f64| {
            let end = (AT.0 + x, AT.1 + y);
            let middle = (end.0 - 320.0, end.1 - CENTRE_Y);
            let whole = Part::whole(CENTRE, 412.0, 1.0);
            let to = Part::middle(CENTRE, 430.0, 1.0).and(whole).shown_from(end, CENTRE, 1.0);
            halfway(AT, middle, middle, whole.shown_from(end, CENTRE, 1.0), to).is_none()
        };
        for (x, y) in [(31.0, 240.0), (609.0, 240.0), (320.0, 81.0), (320.0, 391.0)] {
            assert!(stays(x, y), "{x} {y}");
        }
        // Cut off at the sides or the top, or its square under the panel.
        for (x, y) in [(27.0, 240.0), (613.0, 240.0), (320.0, 77.0), (320.0, 395.0)] {
            assert!(!stays(x, y), "{x} {y}");
        }
    }

    #[test]
    fn it_stays_where_the_map_ends() {
        let end = (AT.0 + 320.0, AT.1 + 90.0);
        let shown = shown(end, 1.0);
        assert_eq!(halfway(AT, (AT.0, end.1 - CENTRE_Y), AT, shown, shown), None);
    }
}
