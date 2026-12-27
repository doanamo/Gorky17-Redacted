//! effects.rs: projectiles and effects drawn between ticks, like the characters (characters.rs).
//!
//! The game moves its effects only on a tick, 30 a second (each object's tick update), and the
//! location's drawing shows them where the last tick left them. Every effect is an object of the
//! game's list with a layout of its own; `ObjectClasses.py` lists the 66 classes that draw in
//! the location's late pass and Runtime/Motion.md, "Projectiles and effects
//! between ticks", what each one moves per tick (read from the decompiled updates). Two ways
//! cover them, both working like characters.rs (the values set to the blend of the last two
//! ticks by the game's fraction before the drawing, and put back after it):
//!
//! **1. Where the draw functions get a position from memory** (the general way, for any class,
//! a weapon's or an enemy's): the three functions every effect draws through take a pointer to
//! its x, y, z: `sprite_draw_world` (f_0045e150: a sprite at a point, with size and alpha),
//! `model_transform_matrix` (f_0044f400: a model at a point with a rotation matrix and a scale)
//! and `set_model_transform` (f_0044f260: a point, an angle and a scale). They are hooked
//! (the original always runs): while the location draws, a pointer into
//! the heap (not the stack, not the exe's globals) is a place the game keeps from tick to tick
//! (an object's field, a smoke puff in a ring, a particle in an array), so it is tracked by its
//! address; its three floats are set to the blend in memory for the rest of the drawing, and the
//! call's own size, alpha, angle and scale (by value, on the stack) are blended with them.
//! Covered so: every projectile, the sprite particles (smoke, sparks), the rocket's smoke trail,
//! the flat particle arrays, debris, the enemies' projectiles and one of their attacks, and
//! whatever else draws so (`ObjectClasses.py` names the classes). Most of the enemies' attack
//! effects do not: they set the model matrix (f_0044f5d0, not hooked) from points on the stack.
//!
//! **2. Where the draw code computes the position itself** (on the stack, from fields the hook
//! cannot see): the bridge names those classes (`world::WorldObject::as_effect`, by their
//! tick's update) and their fields, which are blended in the object before the drawing: the
//! projectiles (the position and the spin the draw turns the model by; the exhaust and glow
//! drawn behind a rocket are computed from them), the particle systems (position and size of
//! each particle), the sparks circling a character (angle and height), the battle messages such
//! as damage numbers (the height in pixels, and an alpha or a colour by the stage), fading texts
//! (two alphas), the energy beam (angle, alpha) and the enemies' attacks that move (made by
//! `attack_effect_start` f_004863c0 by the attack's kind): the particle streams and sprays from
//! the attacker's hands and the shape spinning on a tile (its angle). Their other attacks stand still or are drawn at the attacker's hands (named
//! points of its model, read while the location draws), which do not move during an attack.
//!
//! **Not blended (tick-locked by design):** sprite animation frames (whole frames chosen by a
//! counter or the tick count), the burning ground's grid (fixed cells, frames by tick), the
//! lightning (new random bolts each tick), effects that grow by an integer counter (and the
//! enemies' growing beam: a new jittered point each tick), and anything whose value jumps (more
//! than JUMP units in a tick: spawned, reused).
//! `--no-smooth-projectiles` turns all of this off (the original). With `--log-camera`, a line per drawing:
//! the objects and places blended.

use bridge::effects::{Effect, HAND_SPRAY_MOST, HAND_STREAM_MOST, SPARK_COUNT};
use bridge::models::{model_transform_matrix, set_model_transform};
use bridge::sprites::{SpriteSet, sprite_draw_world};
use bridge::world::{Point, objects};
use bridge::{Flow, Place, Var, place};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// A larger move in one tick is a jump (a new effect at a reused place), not motion. The fastest
/// projectiles move about 10 units a tick (the rocket 8.3).
const JUMP: f32 = 64.0;
/// A larger turn in one tick is not blended.
const TURN: f32 = 2.0;
const TAU: f32 = std::f32::consts::TAU;
/// The most particles of a particle system taken as real (more is a broken count).
const MOST_PARTICLES: u32 = 4096;

/// What a value is, for blending.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Value {
    /// x, y, z (three floats): a jump of more than JUMP is not blended.
    Point,
    /// A float such as a size or an alpha.
    Scalar,
    /// An angle in radians the game keeps within one turn (blended the shorter way round).
    Angle,
    /// An angle that only grows (a spin): blended straight, a jump of more than TURN not.
    Spin,
    /// A whole number of pixels (blended, then rounded).
    Pixels,
    /// A float whose meaning depends on the object's stage (a message's alpha, but its colour
    /// while it flashes): blended only between ticks of the same stage.
    Staged,
    /// The stage tracked with a Staged value: any change is a jump.
    Stage,
}

impl Value {
    fn width(self) -> usize {
        if self == Value::Point { 3 } else { 1 }
    }
}

/// A field of an effect to blend before the drawing.
#[derive(Clone, Copy)]
enum Field {
    Point(Point),
    /// A float: Scalar, Angle or Spin.
    Float(Value, Var<f32>),
    Pixels(Var<i32>),
    /// The value and its stage.
    Staged(Var<f32>, Var<i32>),
}

impl Field {
    /// Where it is: the key it is tracked by.
    fn key(self) -> Place {
        match self {
            Field::Point(p) => p.x().place(),
            Field::Float(_, v) | Field::Staged(v, _) => v.place(),
            Field::Pixels(v) => v.place(),
        }
    }
    fn kinds(self) -> &'static [Value] {
        match self {
            Field::Point(_) => &[Value::Point],
            Field::Float(Value::Angle, _) => &[Value::Angle],
            Field::Float(Value::Spin, _) => &[Value::Spin],
            Field::Float(..) => &[Value::Scalar],
            Field::Pixels(_) => &[Value::Pixels],
            Field::Staged(..) => &[Value::Staged, Value::Stage],
        }
    }
    /// Its values now (whole pixels and the stage as floats).
    fn read(self) -> Vec<f32> {
        match self {
            Field::Point(p) => p.coordinates().map(|v| v.get()).to_vec(),
            Field::Float(_, v) => vec![v.get()],
            Field::Pixels(v) => vec![v.get() as f32],
            Field::Staged(v, stage) => vec![v.get(), stage.get() as f32],
        }
    }
}

/// The fields of an effect to blend, and its name for the log.
fn fields(effect: Effect) -> (Vec<Field>, &'static str) {
    use Field::Float;
    use Value::{Angle, Scalar, Spin};
    match effect {
        Effect::Projectile(p) => (vec![Field::Point(p.position()), Float(Spin, p.spin())], "projectile"),
        Effect::Particles(p) => {
            let n = p.count().get();
            let block = p.block().get().filter(|&b| place(b).is_lasting() && n <= MOST_PARTICLES);
            let fields = block
                .map(|b| (0..n).flat_map(|i| [Field::Point(b.particle(i).position()), Float(Scalar, b.particle(i).size())]).collect())
                .unwrap_or_default();
            (fields, "particles")
        }
        Effect::Sparks(s) => (
            (0..SPARK_COUNT).flat_map(|i| [Float(Angle, s.spark(i).angle()), Float(Scalar, s.spark(i).height())]).collect(),
            "sparks",
        ),
        Effect::Message(m) => (vec![Field::Pixels(m.y()), Field::Staged(m.alpha(), m.stage())], "message"),
        Effect::FadingText(t) => (vec![Float(Scalar, t.alpha()), Float(Scalar, t.second_alpha())], "fading text"),
        Effect::EnergyBeam(b) => (vec![Float(Angle, b.angle()), Float(Scalar, b.alpha())], "energy beam"),
        Effect::HandStream(h) => ((0..h.count().get().min(HAND_STREAM_MOST)).map(|i| Field::Point(h.particle(i).position())).collect(), "hand stream"),
        Effect::HandSpray(h) => ((0..h.count().get().min(HAND_SPRAY_MOST)).map(|i| Field::Point(h.particle(i).position())).collect(), "hand spray"),
        Effect::SpinningTile(t) => (vec![Float(Angle, t.angle())], "spinning tile"),
    }
}

/// The values of one place (up to six floats) after the last two ticks.
#[derive(Clone, Copy)]
struct Track {
    tick: u32,
    previous: [f32; 6],
    current: [f32; 6],
}

/// The blend of one place's values; `kinds` says what each is (Point takes three).
fn blend(kinds: &[Value], previous: &[f32], current: &[f32], fraction: f32) -> [f32; 6] {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
    let mut v = [0.0; 6];
    v[..current.len()].copy_from_slice(current);
    if f >= 1.0 {
        return v;
    }
    let mut i = 0;
    for &k in kinds {
        for j in i..i + k.width() {
            let (a, b) = (previous[j], current[j]);
            v[j] = match k {
                Value::Angle => {
                    let mut d = (b - a) % TAU;
                    if d > TAU / 2.0 {
                        d -= TAU;
                    } else if d < -TAU / 2.0 {
                        d += TAU;
                    }
                    a + d * f
                }
                Value::Pixels => (a + (b - a) * f).round(),
                _ => a + (b - a) * f,
            };
        }
        i += k.width();
    }
    v
}

/// True if the values moved too far in one tick to be motion (or are not numbers).
fn jumped(kinds: &[Value], previous: &[f32], current: &[f32]) -> bool {
    let mut i = 0;
    for &k in kinds {
        for j in i..i + k.width() {
            let d = (current[j] - previous[j]).abs();
            let bad = match k {
                Value::Point | Value::Pixels => !(d <= JUMP),
                Value::Spin => !(d <= TURN),
                Value::Angle | Value::Scalar | Value::Staged => !d.is_finite(),
                Value::Stage => d != 0.0,
            };
            if bad {
                return true;
            }
        }
        i += k.width();
    }
    false
}

/// A value written into memory for the drawing in progress: where, shown, the tick's.
#[derive(Clone, Copy)]
enum Written {
    Float(Var<f32>, f32, f32),
    Pixels(Var<i32>, i32, i32),
}

impl Written {
    fn place(self) -> Place {
        match self {
            Written::Float(v, ..) => v.place(),
            Written::Pixels(v, ..) => v.place(),
        }
    }
}

thread_local! {
    /// The places tracked, by their first value's place.
    static TRACKS: RefCell<HashMap<Place, Track>> = RefCell::new(HashMap::new());
    /// The places seen in the drawing in progress, with the values shown (the hook's second
    /// call for a place, such as the shadow pass and then the picture, gets the same ones).
    static SHOWN: RefCell<HashMap<Place, [f32; 6]>> = RefCell::new(HashMap::new());
    /// Values written into memory for the drawing in progress.
    static WRITTEN: RefCell<Vec<Written>> = const { RefCell::new(Vec::new()) };
    /// The drawing in progress: (tick, fraction), while the location draws with blending on.
    static DRAWING: Cell<Option<(u32, f32)>> = const { Cell::new(None) };
    /// Counts for --log-camera: objects by the rules, places by the hook, of them blended.
    static COUNTS: Cell<(u32, u32, u32)> = const { Cell::new((0, 0, 0)) };
}

/// Tracks the place at `key` with the values `now` and returns the values to show.
fn track(key: Place, kinds: &[Value], now: &[f32], tick: u32, fraction: f32) -> [f32; 6] {
    TRACKS.with(|tracks| {
        let mut tracks = tracks.borrow_mut();
        let mut fresh = [0.0; 6];
        fresh[..now.len()].copy_from_slice(now);
        let t = tracks.entry(key).or_insert(Track { tick, previous: fresh, current: fresh });
        let n = now.len();
        if tick == t.tick.wrapping_add(1) {
            t.previous = t.current;
            t.current = fresh;
        } else if !(tick == t.tick && t.current[..n] == now[..]) {
            t.previous = fresh;
            t.current = fresh;
        }
        t.tick = tick;
        if jumped(kinds, &t.previous[..n], &t.current[..n]) {
            t.previous = t.current;
        }
        blend(kinds, &t.previous[..n], &t.current[..n], fraction)
    })
}

/// With --log-camera: a place's point as the tick left it and as shown (EffectsLog.py).
fn log_point(tick: u32, name: &str, key: Place, now: &[f32], shown: &[f32]) {
    if crate::state().log_camera {
        eprintln!(
            "gorky17: effects: tick {tick} {name} obj {key:#x} now {},{},{} shown {},{},{}",
            now[0], now[1], now[2], shown[0], shown[1], shown[2]
        );
    }
}

/// Writes `shown` into `places` where it differs from `now`, to put back after the drawing.
fn write(places: &[Var<f32>], now: &[f32], shown: &[f32]) {
    WRITTEN.with(|w| {
        let mut w = w.borrow_mut();
        for i in 0..places.len() {
            if shown[i].to_bits() != now[i].to_bits() {
                places[i].set(shown[i]);
                w.push(Written::Float(places[i], shown[i], now[i]));
            }
        }
    });
}

/// Blends one field of an effect.
fn blend_field(field: Field, tick: u32, fraction: f32, name: &str) {
    let now = field.read();
    let key = field.key();
    let shown = track(key, field.kinds(), &now, tick, fraction);
    match field {
        // Whole numbers in the object: blended as floats, written back as whole numbers.
        Field::Pixels(v) => {
            if shown[0] as i32 != now[0] as i32 {
                let value = shown[0] as i32;
                WRITTEN.with(|w| w.borrow_mut().push(Written::Pixels(v, value, v.get())));
                v.set(value);
            }
        }
        Field::Point(p) => {
            write(&p.coordinates(), &now, &shown[..3]);
            log_point(tick, name, key, &now, &shown);
        }
        Field::Float(_, v) | Field::Staged(v, _) => write(&[v], &now[..1], &shown[..1]),
    }
    SHOWN.with(|s| s.borrow_mut().insert(key, shown));
}

/// Before the location's drawing (camera.rs): the effects' fields set to the blend, and the
/// hooks armed for the drawing. Without `blend_now` (--no-smooth-projectiles) the tick's values are shown.
pub fn before_draw(tick: u32, fraction: f32, blend_now: bool) {
    WRITTEN.with(|w| w.borrow_mut().clear());
    SHOWN.with(|s| s.borrow_mut().clear());
    COUNTS.with(|c| c.set((0, 0, 0)));
    // --no-smooth-projectiles: the same tracking with the tick's values shown (nothing written), so that
    // --log-camera can compare the two.
    let fraction = if blend_now { fraction } else { 1.0 };
    let mut count = 0;
    for object in objects(10_000) {
        if object.enabled().get() == 0 {
            continue;
        }
        let Some(effect) = object.as_effect() else { continue };
        count += 1;
        let (fields, name) = fields(effect);
        for field in fields {
            blend_field(field, tick, fraction, name);
        }
    }
    COUNTS.with(|c| c.set((count, 0, 0)));
    DRAWING.with(|d| d.set(Some((tick, fraction))));
}

/// While the location draws, the point a draw function is given set to the blend (in memory,
/// for the rest of the drawing), and its by-value values (`args`, what `kinds` says after the
/// point) blended with it. The values to call the original with, when they changed.
fn blend_call(point: Option<Point>, kinds: &[Value], name: &str, args: &[f32]) -> Option<Vec<f32>> {
    let (tick, fraction) = DRAWING.with(Cell::get)?;
    let point = point?;
    let key = point.x().place();
    if !key.is_lasting() {
        return None;
    }
    let coordinates = point.coordinates();
    // Already blended by an effect's fields or by characters.rs for this drawing: the args only.
    let done = SHOWN.with(|s| s.borrow().get(&key).copied());
    let places = coordinates.map(|v| v.place());
    if done.is_none() && (crate::game::motion::characters::written(point) || WRITTEN.with(|w| w.borrow().iter().any(|e| places.contains(&e.place())))) {
        return None;
    }
    let shown = match done {
        Some(shown) => shown,
        None => {
            let mut now = [0.0f32; 6];
            for i in 0..3 {
                now[i] = coordinates[i].get();
            }
            now[3..3 + args.len()].copy_from_slice(args);
            let len = 3 + args.len();
            let shown = track(key, kinds, &now[..len], tick, fraction);
            write(&coordinates, &now[..3], &shown[..3]);
            log_point(tick, name, key, &now[..3], &shown);
            SHOWN.with(|s| s.borrow_mut().insert(key, shown));
            COUNTS.with(|k| {
                let (o, h, b) = k.get();
                k.set((o, h + 1, b + (shown[..len] != now[..len]) as u32));
            });
            shown
        }
    };
    // The call's own values (only those the drawing passes for this place: a second call with
    // other sizes or alphas, such as a glow, keeps its own).
    let mut out = args.to_vec();
    let mut changed = false;
    for (i, &now) in args.iter().enumerate() {
        let tracked = TRACKS.with(|t| t.borrow().get(&key).map(|t| t.current[3 + i]));
        if tracked == Some(now) && shown[3 + i].to_bits() != now.to_bits() {
            out[i] = shown[3 + i];
            changed = true;
        }
    }
    changed.then_some(out)
}

/// Hook on `sprite_draw_world`: the point, size and alpha blended.
/// A hit's landed drops take another frame (blood.rs, `drop_frame`).
pub fn sprite(this: SpriteSet, point: Option<Point>, frame: u32, size: f32, alpha: f32, red: u32, green: u32, blue: u32) -> Flow {
    let drop_frame = super::blood::drop_frame(frame, point);
    let Some(v) = blend_call(point, &[Value::Point, Value::Scalar, Value::Scalar], "sprite", &[size, alpha]) else {
        if drop_frame != frame {
            sprite_draw_world::original(this, point, drop_frame, size, alpha, red, green, blue);
            return Flow::Done(());
        }
        return Flow::RunOriginal;
    };
    let frame = drop_frame;
    sprite_draw_world::original(this, point, frame, v[0], v[1], red, green, blue);
    Flow::Done(())
}

/// Hook on `model_transform_matrix`: the point and scale blended.
pub fn model(point: Option<Point>, matrix: u32, scale: f32) -> Flow {
    let Some(v) = blend_call(point, &[Value::Point, Value::Scalar], "model", &[scale]) else {
        return Flow::RunOriginal;
    };
    model_transform_matrix::original(point, matrix, v[0]);
    Flow::Done(())
}

/// Hook on `set_model_transform`: the point, angle and scale blended.
pub fn transform(point: Option<Point>, angle: f32, scale: f32) -> Flow {
    let Some(v) = blend_call(point, &[Value::Point, Value::Angle, Value::Scalar], "transform", &[angle, scale]) else {
        return Flow::RunOriginal;
    };
    set_model_transform::original(point, v[0], v[1]);
    Flow::Done(())
}

/// After the drawing: the tick's values back, where the drawing left ours.
pub fn after_draw() {
    DRAWING.with(|d| d.set(None));
    if crate::state().log_camera {
        let (objects, places, blended) = COUNTS.with(Cell::get);
        eprintln!("gorky17: effects: drawn: {objects} objects by rule, {places} places by the hook, {blended} of them blended");
    }
    WRITTEN.with(|written| {
        for w in written.borrow_mut().drain(..).rev() {
            match w {
                Written::Float(v, shown, tick) => {
                    if v.get().to_bits() == shown.to_bits() {
                        v.set(tick);
                    }
                }
                Written::Pixels(v, shown, tick) => {
                    if v.get() == shown {
                        v.set(tick);
                    }
                }
            }
        }
    });
    // Places not drawn this time are forgotten (an effect that ended, a place reused).
    SHOWN.with(|s| {
        let s = s.borrow();
        TRACKS.with(|t| t.borrow_mut().retain(|k, _| s.contains_key(k)));
    });
}

#[cfg(test)]
mod tests {
    use super::{blend, jumped, Value};

    #[test]
    fn blends_points_angles_and_pixels() {
        let k = [Value::Point, Value::Scalar];
        let a = [100.0, -50.0, 0.0, 1.0];
        let b = [90.0, -48.0, 1.0, 0.5];
        assert_eq!(&blend(&k, &a, &b, 0.5)[..4], &[95.0, -49.0, 0.5, 0.75]);
        assert_eq!(&blend(&k, &a, &b, 1.0)[..4], &b);
        assert_eq!(&blend(&k, &a, &b, f32::NAN)[..4], &b);
        assert_eq!(&blend(&k, &a, &b, 0.0)[..4], &a);
        assert!(!jumped(&k, &a, &b));
        assert!(jumped(&k, &a, &[400.0, -50.0, 0.0, 1.0]));
        assert!(jumped(&k, &a, &[f32::NAN, 0.0, 0.0, 1.0]));
        // An angle across the turn: the shorter way.
        let half = blend(&[Value::Angle], &[6.2], &[0.1], 0.5)[0];
        assert!((half - 6.2 - (0.1 + std::f32::consts::TAU - 6.2) / 2.0).abs() < 1e-4);
        assert_eq!(blend(&[Value::Pixels], &[100.0], &[103.0], 0.5)[0], 102.0);
        // A message's colour fading to 0, then its alpha at 1 in the next stage: not blended
        // (the blend would show the text nearly transparent for a tick).
        let staged = [Value::Staged, Value::Stage];
        assert!(jumped(&staged, &[0.03, 2.0], &[1.0, 3.0]));
        assert!(!jumped(&staged, &[0.5, 2.0], &[0.4, 2.0]));
        assert!(jumped(&[Value::Spin], &[0.0], &[3.0]));
        assert!(!jumped(&[Value::Spin], &[0.0], &[0.5]));
    }
}
