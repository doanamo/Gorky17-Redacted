//! effects.rs: projectiles and effects drawn between ticks, like the characters (characters.rs).
//!
//! The game moves its effects only on a tick, 30 a second (each object's vtable +0x24), and the
//! location's drawing shows them where the last tick left them. Every effect is an object of the
//! game's list (0x63bcb8) with a layout of its own; `ObjectClasses.py` lists the 66 classes that
//! draw in the location's late pass (vtable +0x54) and RUNTIME.md, "Projectiles and effects
//! between ticks", what each one moves per tick (read from the decompiled updates). Two ways
//! cover them, both working like characters.rs (the values set to the blend of the last two
//! ticks by the game's fraction, FRACTION, before the drawing, and put back after it):
//!
//! **1. Where the draw functions get a position from memory** (the general way, for any class,
//! a weapon's or an enemy's): the three functions every effect draws through take a pointer to
//! its x, y, z: `sprite_draw_world` (f_0045e150: a sprite at a point, with size and alpha),
//! `model_transform_matrix` (f_0044f400: a model at a point with a rotation matrix and a scale)
//! and `set_model_transform` (f_0044f260: a point, an angle and a scale). They are hooked
//! (hooks.txt, `replace`, the original always runs): while the location draws, a pointer into
//! the heap (not the stack, not the exe's globals) is a place the game keeps from tick to tick
//! (an object's field, a smoke puff in a ring, a particle in an array), so it is tracked by its
//! address; its three floats are set to the blend in memory for the rest of the drawing, and the
//! call's own size, alpha, angle and scale (by value, on the stack) are blended with them.
//! Covered so: every projectile, the sprite particles (smoke, sparks: 0x508f4c, 0x509010,
//! 0x5090d4), the rocket's smoke trail (0x5094b0), the flat particle arrays (0x509ad4, 0x50f3e0),
//! debris (0x509de8), the enemies' projectiles (0x50ac68) and one of their attacks (0x50adf8),
//! and whatever else draws so. Most of the enemies' attack effects do not: they set the model
//! matrix (f_0044f5d0, not hooked) from points on the stack.
//!
//! **2. Where the draw code computes the position itself** (on the stack, from fields the hook
//! cannot see): RULES names those classes by their tick's update (vtable +0x24) and the fields to
//! blend in the object before the drawing: the projectiles (base class, +0x20 `projectile_setup`
//! f_0049b6e0: x, y, z at +0x2e0 and the spin +0x320 the draw turns the model by; the exhaust and
//! glow drawn behind a rocket are computed from them), the particle systems (`particles_update`
//! f_004cc8b0: an array at +0x2e0 of +0x2d0 particles of 0x2c bytes, x, y, z and size), the
//! sparks circling a character (`sparks_update` f_00425f10: 10 of 0x20 bytes at +0x348, angle
//! and height), the battle messages such as damage numbers (`message_update` f_004c8c20: y in
//! pixels +0x300, +0x308 an alpha or a colour by the stage +0x2f4), fading texts
//! (`fading_text_update` f_004cc040: alphas +0x30c, +0x310), the energy beam
//! (`energy_beam_update` f_004a7260: angle +0x2e8, alpha +0x2ec) and
//! the enemies' attacks that move (made by `attack_effect_start` f_004863c0 by the attack's
//! kind): the particle streams from the attacker's hands (`hand_stream_update` f_0049fdc0, up to
//! 180 of 0x1c bytes at +0x2d0, count +0x16a4; `hand_spray_update` f_004a0bf0, up to 70 at
//! +0x2cc, count +0xaa4) and the shape spinning on a tile (`spinning_tile_update` f_004a9820:
//! angle +0x2fc). Their other attacks stand still or are drawn at the attacker's hands (named
//! points of its model, read while the location draws), which do not move during an attack.
//!
//! **Not blended (tick-locked by design):** sprite animation frames (whole frames chosen by a
//! counter or the tick count), the burning ground's grid (0x50aedc: fixed cells, frames by tick),
//! the lightning (0x50b134: new random bolts each tick), effects that grow by an integer counter
//! (0x509d24, and the enemies' growing beam 0x50aad8: a new jittered point each tick), and anything whose value jumps (more than JUMP units in a tick: spawned, reused).
//! `--tick-effects` turns all of this off (the original). With `--log-camera`, a line per drawing:
//! the objects and places blended.

use bridge::raw::{rd32, wr32, Cpu};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

const OBJECTS: u32 = 0x0063_bcb8; // the game's object list
const NEXT: u32 = 0x2c0;
const ACTIVE: u32 = 0x5c; // drawn by the location when not 0

/// The hooked draw functions (hooks.txt).
pub const SPRITE_DRAW_WORLD: u32 = 0x0045_e150;
pub const MODEL_TRANSFORM_MATRIX: u32 = 0x0044_f400;
pub const SET_MODEL_TRANSFORM: u32 = 0x0044_f260;

/// A larger move in one tick is a jump (a new effect at a reused place), not motion. The fastest
/// projectiles move about 10 units a tick (the rocket 8.3).
const JUMP: f32 = 64.0;
/// A larger turn in one tick is not blended.
const TURN: f32 = 2.0;
const TAU: f32 = std::f32::consts::TAU;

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
    /// A float whose meaning depends on the object's stage, an int at this offset from the item
    /// (a message's +0x308 is its alpha, but its colour while it flashes): blended only between
    /// ticks of the same stage.
    Staged(u32),
    /// The stage tracked with a Staged value: any change is a jump.
    Stage,
}

impl Value {
    fn width(self) -> usize {
        if self == Value::Point { 3 } else { 1 }
    }
}

/// A class's fields to blend: where, and what each one is.
struct Field {
    at: u32,
    value: Value,
}

/// Where a class keeps the fields: in the object, or in an array of items.
enum Layout {
    Object(&'static [Field]),
    /// Items at a fixed offset in the object.
    Inline { base: u32, stride: u32, count: u32, fields: &'static [Field] },
    /// Items at a fixed offset in the object, as many as the object's count says (at most `most`,
    /// the room the object has for them).
    Counted { base: u32, stride: u32, count: u32, most: u32, fields: &'static [Field] },
    /// Items in a block the object points to, with their count in the object.
    Pointed { pointer: u32, count: u32, stride: u32, fields: &'static [Field] },
}

struct Rule {
    /// The vtable entry (offset) and the function in it that names the class.
    entry: u32,
    function: u32,
    layout: Layout,
    name: &'static str,
}

const RULES: &[Rule] = &[
    Rule {
        entry: 0x20,
        function: 0x0049_b6e0,
        layout: Layout::Object(&[Field { at: 0x2e0, value: Value::Point }, Field { at: 0x320, value: Value::Spin }]),
        name: "projectile",
    },
    Rule {
        entry: 0x24,
        function: 0x004c_c8b0,
        layout: Layout::Pointed {
            pointer: 0x2e0,
            count: 0x2d0,
            stride: 0x2c,
            fields: &[Field { at: 0, value: Value::Point }, Field { at: 0xc, value: Value::Scalar }],
        },
        name: "particles",
    },
    Rule {
        entry: 0x24,
        function: 0x0042_5f10,
        layout: Layout::Inline {
            base: 0x348,
            stride: 0x20,
            count: 10,
            fields: &[Field { at: 0, value: Value::Angle }, Field { at: 8, value: Value::Scalar }],
        },
        name: "sparks",
    },
    Rule {
        entry: 0x24,
        function: 0x004c_8c20,
        layout: Layout::Object(&[Field { at: 0x300, value: Value::Pixels }, Field { at: 0x308, value: Value::Staged(0x2f4) }]),
        name: "message",
    },
    Rule {
        entry: 0x24,
        function: 0x004c_c040,
        layout: Layout::Object(&[Field { at: 0x30c, value: Value::Scalar }, Field { at: 0x310, value: Value::Scalar }]),
        name: "fading text",
    },
    Rule {
        entry: 0x24,
        function: 0x004a_7260,
        layout: Layout::Object(&[Field { at: 0x2e8, value: Value::Angle }, Field { at: 0x2ec, value: Value::Scalar }]),
        name: "energy beam",
    },
    Rule {
        entry: 0x24,
        function: 0x0049_fdc0,
        layout: Layout::Counted {
            base: 0x2d0,
            stride: 0x1c,
            count: 0x16a4,
            most: 180,
            fields: &[Field { at: 0, value: Value::Point }],
        },
        name: "hand stream",
    },
    Rule {
        entry: 0x24,
        function: 0x004a_0bf0,
        layout: Layout::Counted {
            base: 0x2cc,
            stride: 0x1c,
            count: 0xaa4,
            most: 70,
            fields: &[Field { at: 0, value: Value::Point }],
        },
        name: "hand spray",
    },
    Rule {
        entry: 0x24,
        function: 0x004a_9820,
        layout: Layout::Object(&[Field { at: 0x2fc, value: Value::Angle }]),
        name: "spinning tile",
    },
];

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
                Value::Angle | Value::Scalar | Value::Staged(_) => !d.is_finite(),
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

thread_local! {
    /// The places tracked, by their first float's address.
    static TRACKS: RefCell<HashMap<u32, Track>> = RefCell::new(HashMap::new());
    /// The places seen in the drawing in progress, with the values shown (the hook's second
    /// call for a place, such as the shadow pass and then the picture, gets the same ones).
    static SHOWN: RefCell<HashMap<u32, [f32; 6]>> = RefCell::new(HashMap::new());
    /// Values written into memory for the drawing in progress: (address, shown, the tick's).
    static WRITTEN: RefCell<Vec<(u32, u32, u32)>> = const { RefCell::new(Vec::new()) };
    /// The drawing in progress: (tick, fraction), while the location draws with blending on.
    static DRAWING: Cell<Option<(u32, f32)>> = const { Cell::new(None) };
    /// Counts for --log-camera: objects by the rules, places by the hook, of them blended.
    static COUNTS: Cell<(u32, u32, u32)> = const { Cell::new((0, 0, 0)) };
}

/// A place the game keeps from tick to tick: the heap or a VirtualAlloc region (kernel32.rs,
/// virtual_memory.rs), not the stack and not the exe's globals.
fn kept(p: u32, esp: u32) -> bool {
    (0x1000_0000..0x7ff0_0000).contains(&p) && !(esp..esp.saturating_add(0x10_0000)).contains(&p)
}

/// Tracks the place at `key` with the values `now` and returns the values to show.
fn track(key: u32, kinds: &[Value], now: &[f32], tick: u32, fraction: f32) -> [f32; 6] {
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
fn log_point(tick: u32, name: &str, key: u32, now: &[f32], shown: &[f32]) {
    if crate::state().log_camera {
        eprintln!(
            "gorky17: effects: tick {tick} {name} obj {key:#x} now {},{},{} shown {},{},{}",
            now[0], now[1], now[2], shown[0], shown[1], shown[2]
        );
    }
}

/// Writes `shown` into memory at `addresses` where it differs, to put back after the drawing.
fn write(addresses: &[u32], now: &[f32], shown: &[f32]) {
    WRITTEN.with(|w| {
        let mut w = w.borrow_mut();
        for i in 0..addresses.len() {
            if shown[i].to_bits() != now[i].to_bits() {
                wr32(addresses[i], shown[i].to_bits());
                w.push((addresses[i], shown[i].to_bits(), now[i].to_bits()));
            }
        }
    });
}

/// Blends the fields of one item (an object or an array entry) at `base` by the rule's fields.
fn blend_fields(base: u32, fields: &[Field], tick: u32, fraction: f32, name: &str) -> bool {
    let mut moved = false;
    for field in fields {
        let n = field.value.width();
        let addresses: Vec<u32> = (0..n as u32).map(|i| base + field.at + 4 * i).collect();
        let now: Vec<f32> = addresses.iter().map(|&a| f32::from_bits(rd32(a))).collect();
        // Pixels are whole numbers in the object (an int): blended as floats, written back as ints.
        let mut now_f: Vec<f32> = if field.value == Value::Pixels { addresses.iter().map(|&a| rd32(a) as i32 as f32).collect() } else { now.clone() };
        // A staged value is tracked with its stage, so that a new stage starts afresh.
        let staged;
        let kinds: &[Value] = match field.value {
            Value::Staged(stage) => {
                now_f.push(rd32(base + stage) as i32 as f32);
                staged = [field.value, Value::Stage];
                &staged
            }
            _ => std::slice::from_ref(&field.value),
        };
        let shown = track(base + field.at, kinds, &now_f, tick, fraction);
        if field.value == Value::Pixels {
            if shown[0] as i32 != now_f[0] as i32 {
                let v = shown[0] as i32 as u32;
                WRITTEN.with(|w| w.borrow_mut().push((addresses[0], v, rd32(addresses[0]))));
                wr32(addresses[0], v);
                moved = true;
            }
        } else {
            moved |= shown[..n] != now[..];
            write(&addresses, &now, &shown[..n]);
            if field.value == Value::Point {
                log_point(tick, name, base + field.at, &now, &shown);
            }
        }
        SHOWN.with(|s| s.borrow_mut().insert(base + field.at, shown));
    }
    moved
}

/// Before the location's drawing (camera.rs): the rules' objects set to the blend, and the hook
/// armed for the drawing. Without `blend_now` (--tick-effects) the tick's values are shown.
pub fn before_draw(tick: u32, fraction: f32, blend_now: bool) {
    WRITTEN.with(|w| w.borrow_mut().clear());
    SHOWN.with(|s| s.borrow_mut().clear());
    COUNTS.with(|c| c.set((0, 0, 0)));
    // --tick-effects: the same tracking with the tick's values shown (nothing written), so that
    // --log-camera can compare the two.
    let fraction = if blend_now { fraction } else { 1.0 };
    let mut object = rd32(OBJECTS);
    let mut count = 0;
    let mut objects = 0;
    while (0x40_0000..0x7ff0_0000).contains(&object) && count < 10_000 {
        count += 1;
        let here = object;
        object = rd32(object + NEXT);
        let vtable = rd32(here);
        if rd32(here + ACTIVE) == 0 || !(0x40_0000..0x80_0000).contains(&vtable) {
            continue;
        }
        let Some(rule) = RULES.iter().find(|r| rd32(vtable + r.entry) == r.function) else { continue };
        objects += 1;
        match rule.layout {
            Layout::Object(fields) => {
                blend_fields(here, fields, tick, fraction, rule.name);
            }
            Layout::Inline { base, stride, count, fields } => {
                for i in 0..count {
                    blend_fields(here + base + i * stride, fields, tick, fraction, rule.name);
                }
            }
            Layout::Counted { base, stride, count, most, fields } => {
                for i in 0..rd32(here + count).min(most) {
                    blend_fields(here + base + i * stride, fields, tick, fraction, rule.name);
                }
            }
            Layout::Pointed { pointer, count, stride, fields } => {
                let block = rd32(here + pointer);
                let n = rd32(here + count);
                if kept(block, 0) && n <= 4096 {
                    for i in 0..n {
                        blend_fields(block + i * stride, fields, tick, fraction, rule.name);
                    }
                }
            }
        }
    }
    COUNTS.with(|c| c.set((objects, 0, 0)));
    DRAWING.with(|d| d.set(Some((tick, fraction))));
}

/// One of the hooked draw functions has been called (hooks.txt `replace`): while the location
/// draws, the position it is given (and its size, alpha, angle or scale) set to the blend.
/// Always lets the original run.
pub fn draw_call(c: &mut Cpu, function: u32) -> bool {
    let Some((tick, fraction)) = DRAWING.with(Cell::get) else { return false };
    let p = bridge::raw::arg(c, 0);
    if !kept(p, c.esp) {
        return false;
    }
    // The by-value arguments to blend with the point: their stack slots (argument numbers).
    let (kinds, args): (&[Value], &[u32]) = match function {
        // (point, frame, size, alpha, r, g, b)
        SPRITE_DRAW_WORLD => (&[Value::Point, Value::Scalar, Value::Scalar], &[2, 3]),
        // (point, rotation matrix, scale)
        MODEL_TRANSFORM_MATRIX => (&[Value::Point, Value::Scalar], &[2]),
        // (point, angle, scale)
        SET_MODEL_TRANSFORM => (&[Value::Point, Value::Angle, Value::Scalar], &[1, 2]),
        _ => return false,
    };
    let point = [p, p + 4, p + 8];
    // Already blended by a rule or by characters.rs for this drawing: the args only.
    let done = SHOWN.with(|s| s.borrow().get(&p).copied());
    if done.is_none() && (crate::characters::written(p) || WRITTEN.with(|w| w.borrow().iter().any(|e| point.contains(&e.0)))) {
        return false;
    }
    let slot = |n: u32| c.esp + 4 + 4 * n;
    let shown = match done {
        Some(shown) => shown,
        None => {
            let mut now = [0.0f32; 6];
            for i in 0..3 {
                now[i] = f32::from_bits(rd32(point[i]));
            }
            for (i, &n) in args.iter().enumerate() {
                now[3 + i] = f32::from_bits(rd32(slot(n)));
            }
            let len = 3 + args.len();
            let shown = track(p, kinds, &now[..len], tick, fraction);
            write(&point, &now[..3], &shown[..3]);
            let name = match function {
                SPRITE_DRAW_WORLD => "sprite",
                MODEL_TRANSFORM_MATRIX => "model",
                _ => "transform",
            };
            log_point(tick, name, p, &now[..3], &shown);
            SHOWN.with(|s| s.borrow_mut().insert(p, shown));
            COUNTS.with(|k| {
                let (o, h, b) = k.get();
                k.set((o, h + 1, b + (shown[..len] != now[..len]) as u32));
            });
            shown
        }
    };
    // The call's own values (only those the drawing passes for this place: a second call with
    // other sizes or alphas, such as a glow, keeps its own).
    for (i, &n) in args.iter().enumerate() {
        let now = f32::from_bits(rd32(slot(n)));
        let tracked = TRACKS.with(|t| t.borrow().get(&p).map(|t| t.current[3 + i]));
        if tracked == Some(now) {
            wr32(slot(n), shown[3 + i].to_bits());
        }
    }
    false
}

/// After the drawing: the tick's values back, where the drawing left ours.
pub fn after_draw() {
    DRAWING.with(|d| d.set(None));
    if crate::state().log_camera {
        let (objects, places, blended) = COUNTS.with(Cell::get);
        eprintln!("gorky17: effects: drawn: {objects} objects by rule, {places} places by the hook, {blended} of them blended");
    }
    WRITTEN.with(|written| {
        for (address, shown, tick) in written.borrow_mut().drain(..).rev() {
            if rd32(address) == shown {
                wr32(address, tick);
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
        let staged = [Value::Staged(0x2f4), Value::Stage];
        assert!(jumped(&staged, &[0.03, 2.0], &[1.0, 3.0]));
        assert!(!jumped(&staged, &[0.5, 2.0], &[0.4, 2.0]));
        assert!(jumped(&[Value::Spin], &[0.0], &[3.0]));
        assert!(!jumped(&[Value::Spin], &[0.0], &[0.5]));
    }
}
