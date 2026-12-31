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
//! of more than `jump` units or a turn of more than TURN radians in one tick (a character placed
//! somewhere), values changed outside a tick. Several ticks between drawings (a slow frame, up
//! to MAX_GAP): the move over them is spread evenly (`after_gap`), so the blend goes on.
//!
//! **A character another one holds** (the Cutter Pill lifts its target on its claw): the holder's
//! draw state `DRAW_HOLDING` moves the held one to an attachment of its model over 10 ticks
//! (`hold_weight` rising by 0.1 a tick), keeps it there, and `DRAW_RELEASING` lets it go back the
//! same way. The holder's drawing works out the attachment in the pose it has just drawn and sets
//! the held one's draw offset to (attachment − its place) × the weight; the held one, drawn after
//! it in the object list, is drawn there. Held, it follows the blended hand already, but the
//! weight steps once a tick: lifted and put down in 10 steps of a few units. So the weight is
//! blended too, and on the tick the release ends (the game clears the state, the weight and the
//! offset at once) the last offset is drawn shrinking to nothing, as the next step would have.
//! By default claw_lift.rs draws the held one by the claw's height instead of the weight.
//!
//! **A walk** starts and stops gently: walk_ease.rs gives the place on each tick instead, and
//! stride.rs the legs.
//!
//! `--no-smooth-characters` turns this off (the original). With `--log-camera` (a study) a line per
//! character and drawing: the tick's values and the ones shown, and one per hold.

use super::stride::{self, Stride};
use super::walk_ease::{self, Places, Way};
use crate::game::battle::turn_speed::{self, Behind, Does};
use crate::game::battle::walk_speed;
use bridge::Var;
use bridge::battle::BATTLE_RUNNING;
use bridge::characters::{Character, DRAW_HOLDING, DRAW_RELEASING, WALK_SCALE};
use bridge::heroes::{ACTIVE_HERO, Hero};
use bridge::world::{Point, WorldObject, objects};
use std::cell::RefCell;
use std::collections::HashMap;

/// Whom the player walks with: the active hero, out of battle.
pub fn walker() -> Option<WorldObject> {
    ACTIVE_HERO.get().filter(|_| BATTLE_RUNNING.get() == 0).map(Hero::object)
}

/// A larger move in one tick is a jump, not walking (walking moves about 5 units a tick), where a
/// location's scale is 1 or less.
const JUMP: f32 = 64.0;
/// A larger turn in one tick is not blended (turning moves about 0.1 radians a tick).
const TURN: f32 = 1.5;

/// From this share of its full speed on a walking character is on its way: a turn is a corner then.
const UNDER_WAY: f32 = 0.7;

/// Most ticks between two drawings that are still taken as one slow stretch of walking.
pub const MAX_GAP: u32 = 8;

/// The longest move in one tick that isn't a jump, in the location's units: on the largest maps
/// (`WALK_SCALE` 7.83 in `04__city_mfd`) a walk's step onto a square is
/// longer than `JUMP`.
pub fn jump() -> f32 {
    JUMP * WALK_SCALE.get().max(1.0)
}

#[derive(Clone, Copy)]
struct Track {
    tick: u32,
    previous: [f32; 4],
    current: [f32; 4],
}

/// A holder's hold (`DRAW_HOLDING`, `DRAW_RELEASING`) over the ticks.
#[derive(Clone, Copy)]
struct Hold {
    tick: u32,
    held: Character,
    previous: f32,
    current: f32,
    /// The weight this drawing shows.
    shown: f32,
    /// The held one's draw offset per unit of weight, as the holder's last drawing set it.
    per_weight: Option<[f32; 3]>,
    /// The game has ended the release on `tick`: the last offset is drawn shrinking.
    ended: bool,
}

thread_local! {
    static TRACKS: RefCell<HashMap<WorldObject, Track>> = RefCell::new(HashMap::new());
    static PLACES: RefCell<HashMap<WorldObject, Places>> = RefCell::new(HashMap::new());
    static STRIDES: RefCell<HashMap<WorldObject, Stride>> = RefCell::new(HashMap::new());
    static BEHIND: RefCell<HashMap<WorldObject, Behind>> = RefCell::new(HashMap::new());
    static HOLDS: RefCell<HashMap<WorldObject, Hold>> = RefCell::new(HashMap::new());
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
/// still until the next tick (a turning enemy stuttered). A move of more than `jump` or TURN over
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
    (0..3).any(|i| (current[i] - previous[i]).abs() > jump()) || turn(previous[3], current[3]).abs() > TURN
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
                let Some(character) = here.as_character() else { continue };
                let Some(at) = character.placement() else { continue };
                seen.push(here);
                hold_before_draw(here, character, tick, fraction, blend_now, &mut written);
                let game = at.map(|v| v.get());
                // A unit the end of its turn has put straight still turns there (turn_speed.rs).
                let mut now = game;
                now[3] += turn_speed::still_to_turn(character, tick);
                let walker = blend_now && crate::state().smooth_walking && here.is_fighter();
                let mut corner = false;
                if walker && crate::state().planted_feet {
                    // One placed elsewhere faces there at once.
                    if tracks.get(&here).is_some_and(|t| (0..3).any(|i| (now[i] - t.current[i]).abs() > jump())) {
                        BEHIND.with(|behind| behind.borrow_mut().remove(&here));
                    }
                    let step = character.walk_speed().get() * WALK_SCALE.get() * walk_speed::share();
                    let on_its_way = tracks.get(&here).is_some_and(|t| (t.current[0] - t.previous[0]).hypot(t.current[1] - t.previous[1]) > UNDER_WAY * step);
                    let does = match walk_ease::walks(character) || character.walk_playing().get() != 0 {
                        false => Does::Stands,
                        true if on_its_way => Does::Walks,
                        true => Does::SetsOff,
                    };
                    let left = BEHIND.with(|behind| {
                        let mut behind = behind.borrow_mut();
                        let behind = behind.entry(here).or_insert_with(|| Behind::new(tick, now[3]));
                        let left = behind.follow(tick, now[3], does, MAX_GAP);
                        corner = behind.corner();
                        left
                    });
                    now[3] -= left;
                }
                let mut ahead = None;
                if walker {
                    let place = [game[0], game[1], game[2]];
                    let (eased, places) = PLACES.with(|places| {
                        let mut places = places.borrow_mut();
                        let places = places.entry(here).or_insert_with(|| Places::new(tick, place));
                        (places.eased(tick, place, walk_ease::walks(character), (jump(), MAX_GAP)), *places)
                    });
                    now[..3].copy_from_slice(&eased);
                    if crate::state().planted_feet {
                        let step = character.walk_speed().get() * WALK_SCALE.get() * walk_speed::share();
                        ahead = Some(places.ahead(&walk_ease::walk_ahead(character), step, turn_speed::Ahead::new(character, game[3])));
                    }
                }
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
                if walker {
                    let way = (0..3).map(|i| (t.current[i] - t.previous[i]).powi(2)).sum::<f32>().sqrt();
                    let to_turn = turn(shown[3], game[3]) + turn_speed::turn_under_way(character);
                    let goes = ahead.map(|(places, ends)| Way::new([&[t.previous, t.current].map(|at| [at[0], at[1]]), &places[..]].concat(), 0.0, ends));
                    STRIDES.with(|strides| {
                        strides.borrow_mut().entry(here).or_insert_with(|| Stride::new(tick)).before_draw(character, tick, fraction, way, &stride::Places { drawn: shown, game, to_turn, way: goes.as_ref(), corner })
                    });
                }
                if crate::state().log_camera {
                    eprintln!(
                        "gorky17: characters: tick {tick} obj {:#x} now {},{},{},{} shown {},{},{},{}",
                        at[0].place(),
                        game[0], game[1], game[2], game[3], shown[0], shown[1], shown[2], shown[3]
                    );
                }
                for i in 0..4 {
                    if shown[i] != game[i] {
                        at[i].set(shown[i]);
                        written.push((at[i], shown[i], game[i]));
                    }
                }
            }
        });
        tracks.retain(|k, _| seen.contains(k));
    });
    STRIDES.with(|strides| strides.borrow_mut().retain(|k, _| seen.contains(k)));
    PLACES.with(|places| places.borrow_mut().retain(|k, _| seen.contains(k)));
    BEHIND.with(|behind| behind.borrow_mut().retain(|k, _| seen.contains(k)));
    HOLDS.with(|holds| holds.borrow_mut().retain(|k, _| seen.contains(k)));
}

/// The scalar `previous` to `current` at `fraction`.
fn mix(previous: f32, current: f32, fraction: f32) -> f32 {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
    if f >= 1.0 { current } else { previous + (current - previous) * f }
}

/// A holder's part of `before_draw`: its hold weight blended between ticks, or, on the tick its
/// release has ended, the held one's last offset drawn shrinking.
fn hold_before_draw(
    here: WorldObject,
    holder: Character,
    tick: u32,
    fraction: f32,
    blend_now: bool,
    written: &mut Vec<(Var<f32>, f32, f32)>,
) {
    HOLDS.with(|holds| {
        let mut holds = holds.borrow_mut();
        let state = holder.draw_state().get();
        let held = holder.held().get_checked();
        let holding = state == DRAW_HOLDING || state == DRAW_RELEASING;
        match held.filter(|_| holding && holder.hold_attachment().get() >= 0) {
            Some(held) => {
                let w = holder.hold_weight().get();
                let fresh = Hold { tick, held, previous: w, current: w, shown: w, per_weight: None, ended: false };
                let h = holds.entry(here).or_insert(fresh);
                if h.ended || h.held != held {
                    *h = fresh;
                }
                let gap = tick.wrapping_sub(h.tick);
                if gap == 1 {
                    h.previous = h.current;
                    h.current = w;
                } else if (2..=MAX_GAP).contains(&gap) {
                    h.previous = w - (w - h.current) / gap as f32;
                    h.current = w;
                } else if !(gap == 0 && w == h.current) {
                    *h = Hold { per_weight: h.per_weight, ..fresh };
                }
                h.tick = tick;
                h.shown = if blend_now { mix(h.previous, h.current, fraction) } else { w };
                if h.shown != w {
                    holder.hold_weight().set(h.shown);
                    written.push((holder.hold_weight(), h.shown, w));
                }
            }
            None => {
                let Some(h) = holds.get_mut(&here) else { return };
                if !h.ended {
                    // The release ended on this tick if the last tick still showed some weight.
                    if !blend_now || tick.wrapping_sub(h.tick) != 1 || h.current <= 0.0 || h.per_weight.is_none() {
                        holds.remove(&here);
                        return;
                    }
                    *h = Hold { tick, previous: h.current, current: 0.0, ended: true, ..*h };
                }
                if tick != h.tick {
                    holds.remove(&here);
                    return;
                }
                let Some(per_weight) = h.per_weight else { return };
                h.shown = mix(h.previous, 0.0, fraction);
                let offsets = [h.held.draw_offset_x(), h.held.draw_offset_y(), h.held.draw_offset_z()];
                for i in 0..3 {
                    let (var, shown) = (offsets[i], per_weight[i] * h.shown);
                    let game = var.get();
                    var.set(shown);
                    written.push((var, shown, game));
                }
            }
        }
        if crate::state().log_camera
            && let Some(h) = holds.get(&here)
        {
            eprintln!(
                "gorky17: characters: tick {tick} hold weight {} shown {}{}",
                holder.hold_weight().get(),
                h.shown,
                if h.ended { " (released)" } else { "" }
            );
        }
    });
}

/// True if this drawing has set one of a point's coordinates (effects.rs leaves them alone).
pub fn written(point: Point) -> bool {
    let coordinates = point.coordinates();
    WRITTEN.with(|w| w.borrow().iter().any(|e| coordinates.contains(&e.0)))
}

/// After the drawing: the tick's values back, where the drawing left ours. Each hold's offset per
/// unit of weight is kept from the drawing, for the end of a release.
pub fn after_draw() {
    stride::after_draw();
    HOLDS.with(|holds| {
        for h in holds.borrow_mut().values_mut() {
            if !h.ended && h.shown > 0.01 {
                let offset = [h.held.draw_offset_x().get(), h.held.draw_offset_y().get(), h.held.draw_offset_z().get()];
                h.per_weight = Some(offset.map(|v| v / h.shown));
            }
        }
    });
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
    use super::{after_gap, blend, jumped, mix, turn};

    #[test]
    fn mixes_the_hold_weight() {
        assert!((mix(0.3, 0.4, 0.5) - 0.35).abs() < 1e-6);
        assert_eq!(mix(0.3, 0.4, 1.0), 0.4);
        assert_eq!(mix(0.1, 0.0, 0.0), 0.1);
        assert_eq!(mix(0.1, 0.0, f32::NAN), 0.0);
    }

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
