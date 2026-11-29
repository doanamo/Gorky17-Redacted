//! characters.rs: the characters drawn between ticks, so they move as smoothly as the camera.
//!
//! The game moves its characters only on a tick, 30 a second, like its camera. Their poses are
//! already blended between ticks (`animation_blend`, f_0044fdc0), but their place in the world
//! was not: once the camera moved on every frame (camera.rs), a walking character stood still on
//! screen every other frame and jumped on the next, against the moving scenery.
//!
//! **Where the position is:** a character is an object of the game's list whose 3D drawing is
//! `character_draw` (f_0042a2e0); the location's drawing calls it for every object it draws.
//! It draws the model through `character_draw_model` (f_0042a080), which reads x, y and z and
//! the angle (radians) through four pointers in the character, and sets the model's world
//! transform from them (`set_model_transform`, f_0044f260).
//!
//! **How:** as for the camera: before each drawing of the location the four values are set to
//! the blend of where the last two ticks left them, by the game's fraction (the angle the
//! shorter way round); after the drawing the tick's values are put back (unless the drawing
//! changed them itself), so the game's decisions see the original's state. Not blended: a move
//! of more than JUMP units or a turn of more than TURN radians in one tick (a character placed
//! somewhere), values changed outside a tick. Several ticks between drawings (a slow frame, up
//! to MAX_GAP): the move over them is spread evenly (`after_gap`), so the blend goes on.
//! `--no-smooth-characters` turns this off (the original). With `--log-camera` (a study) a line per
//! character and drawing: the tick's values and the ones shown.

use bridge::Var;
use bridge::world::{Point, WorldObject, objects};
use std::cell::RefCell;
use std::collections::HashMap;

/// A larger move in one tick is a jump, not walking (walking moves about 5 units a tick).
const JUMP: f32 = 64.0;
/// A larger turn in one tick is not blended (turning moves about 0.1 radians a tick).
const TURN: f32 = 1.5;

/// Most ticks between two drawings that are still taken as one slow stretch of walking.
const MAX_GAP: u32 = 8;

#[derive(Clone, Copy)]
struct Track {
    tick: u32,
    previous: [f32; 4],
    current: [f32; 4],
}

thread_local! {
    static TRACKS: RefCell<HashMap<WorldObject, Track>> = RefCell::new(HashMap::new());
    /// Values written for the drawing in progress: (where, shown, the tick's).
    static WRITTEN: RefCell<Vec<(Var<f32>, f32, f32)>> = const { RefCell::new(Vec::new()) };
}

/// The shorter way from `a` to `b` around a circle of radians.
fn turn(a: f32, b: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let d = (b - a) % tau;
    if d > tau / 2.0 {
        d - tau
    } else if d < -tau / 2.0 {
        d + tau
    } else {
        d
    }
}

fn blend(previous: [f32; 4], current: [f32; 4], fraction: f32) -> [f32; 4] {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
    let mut v = [0.0; 4];
    for i in 0..3 {
        v[i] = previous[i] + (current[i] - previous[i]) * f;
    }
    v[3] = previous[3] + turn(previous[3], current[3]) * f;
    if f >= 1.0 {
        v = current; // exactly the tick's values, angle not wrapped differently
    }
    v
}

/// The values a tick before `now`, when `gap` ticks passed since `old` was seen (drawings
/// skipped them: a slow frame): the move spread evenly, so the blend goes on from where the
/// last drawing left off. Without it the character showed the new values at once and then stood
/// still until the next tick (a turning enemy stuttered). A move of more than JUMP or TURN over
/// the whole gap is a placement: no blend.
fn after_gap(old: [f32; 4], now: [f32; 4], gap: u32) -> [f32; 4] {
    if jumped(old, now) {
        return now;
    }
    let n = gap as f32;
    let mut v = now;
    for i in 0..3 {
        v[i] = now[i] - (now[i] - old[i]) / n;
    }
    v[3] = now[3] - turn(old[3], now[3]) / n;
    v
}

fn jumped(previous: [f32; 4], current: [f32; 4]) -> bool {
    (0..3).any(|i| (current[i] - previous[i]).abs() > JUMP) || turn(previous[3], current[3]).abs() > TURN
}

/// Before the location's drawing: tracks every character and, with `blend`, sets the values
/// it is drawn from to the blended ones.
pub fn before_draw(tick: u32, fraction: f32, blend_now: bool) {
    let mut seen = Vec::new();
    TRACKS.with(|tracks| {
        let mut tracks = tracks.borrow_mut();
        WRITTEN.with(|written| {
            let mut written = written.borrow_mut();
            written.clear();
            for here in objects(10_000) {
                if here.enabled().get() == 0 {
                    continue;
                }
                let Some(at) = here.as_character().and_then(|c| c.placement()) else {
                    continue;
                };
                seen.push(here);
                let now = at.map(|v| v.get());
                let t = tracks.entry(here).or_insert(Track { tick, previous: now, current: now });
                let gap = tick.wrapping_sub(t.tick);
                if gap == 1 {
                    t.previous = t.current;
                    t.current = now;
                } else if (2..=MAX_GAP).contains(&gap) {
                    t.previous = after_gap(t.current, now, gap);
                    t.current = now;
                } else if !(gap == 0 && now == t.current) {
                    t.previous = now;
                    t.current = now;
                }
                t.tick = tick;
                if jumped(t.previous, t.current) {
                    t.previous = t.current;
                }
                let shown = if blend_now { blend(t.previous, t.current, fraction) } else { now };
                if crate::state().log_camera {
                    eprintln!(
                        "gorky17: characters: tick {tick} obj {:#x} now {},{},{},{} shown {},{},{},{}",
                        at[0].place(),
                        now[0], now[1], now[2], now[3], shown[0], shown[1], shown[2], shown[3]
                    );
                }
                for i in 0..4 {
                    if shown[i] != now[i] {
                        at[i].set(shown[i]);
                        written.push((at[i], shown[i], now[i]));
                    }
                }
            }
        });
        tracks.retain(|k, _| seen.contains(k));
    });
}

/// True if this drawing has set one of a point's coordinates (effects.rs leaves them alone).
pub fn written(point: Point) -> bool {
    let coordinates = point.coordinates();
    WRITTEN.with(|w| w.borrow().iter().any(|e| coordinates.contains(&e.0)))
}

/// After the drawing: the tick's values back, where the drawing left ours.
pub fn after_draw() {
    WRITTEN.with(|written| {
        for (at, shown, tick) in written.borrow_mut().drain(..).rev() {
            if at.get().to_bits() == shown.to_bits() {
                at.set(tick);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{after_gap, blend, jumped, turn};

    #[test]
    fn gap_spreads_the_move() {
        let old = [100.0, 0.0, 0.0, 3.0];
        let now = [110.0, 0.0, 0.0, 3.4];
        let p = after_gap(old, now, 2);
        assert_eq!(&p[..3], &[105.0, 0.0, 0.0]);
        assert!((p[3] - 3.2).abs() < 1e-5);
        assert_eq!(after_gap(old, [200.0, 0.0, 0.0, 3.0], 2), [200.0, 0.0, 0.0, 3.0]);
    }

    #[test]
    fn blends_positions_and_angles() {
        let a = [100.0, -50.0, 0.0, 3.0];
        let b = [90.0, -48.0, 1.0, -3.0]; // the angle crosses ±π
        let half = blend(a, b, 0.5);
        assert_eq!(&half[..3], &[95.0, -49.0, 0.5]);
        assert!((half[3] - (3.0 + turn(3.0, -3.0) / 2.0)).abs() < 1e-5);
        assert!(turn(3.0, -3.0) > 0.0 && turn(3.0, -3.0) < 0.3);
        assert_eq!(blend(a, b, 1.0), b);
        assert_eq!(blend(a, b, 0.0), a);
        assert_eq!(blend(a, b, f32::NAN), b);
        assert!(!jumped(a, b));
        assert!(jumped(a, [200.0, -50.0, 0.0, 3.0]));
        assert!(jumped(a, [100.0, -50.0, 0.0, 1.0]));
    }
}
