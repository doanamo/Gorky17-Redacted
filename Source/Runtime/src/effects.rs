//! effects.rs: flying projectiles drawn between ticks, like the characters (characters.rs).
//!
//! The game moves a projectile only on a tick, 30 a second; the location's drawing then shows
//! it where the last tick left it. Effects are objects of the game's list (0x63bcb8) of many
//! classes, each with its own layout and its own draw entry; the classes that draw the world
//! position of one thing are listed in KINDS (RUNTIME.md, "Projectiles and effects between
//! ticks"): the entry of the vtable that draws (+0x54 for the effects, drawn after the characters
//! by `location_frame`, f_004205b0), its address, and where the position (3 floats) is.
//!
//! **How:** as for the characters: before each drawing of the location the position of every
//! object of a listed class is set to the blend of where the last two ticks left it, by the
//! game's fraction; after the drawing the tick's values are put back (unless the drawing changed
//! them itself). Not blended: a move of more than JUMP units in one tick, an object seen for the
//! first time, several ticks between drawings. `--tick-effects` turns this off (the original).
//! With `--log-camera` a line per object and drawing.
//!
//! **Not done (kept tick-locked or not yet understood):** the particle systems and sprite effects
//! (explosions, fire, smoke, muzzle flashes: classes 0x509b98, 0x5094b0, 0x50925c, 0x508f4c, which
//! keep arrays of particles or screen positions and animate by frame counters); see TODO.md.

use crate::cpu::{rd32, wr32};
use std::cell::RefCell;
use std::collections::HashMap;

const OBJECTS: u32 = 0x0063_bcb8; // the game's object list
const NEXT: u32 = 0x2c0;
const ACTIVE: u32 = 0x5c; // drawn by the location when not 0
struct Kind {
    /// What the class draws with: the vtable entry (offset) and the function in it.
    entry: u32,
    draw: u32,
    /// Offset of the three floats (x, y, z) in the object.
    at: u32,
    /// A larger move in one tick is a jump, not flight.
    jump: f32,
    name: &'static str,
}

const KINDS: &[Kind] = &[
    // The rocket (the rocket launcher's missile): x, y, z at +0x2e0 (`rocket_draw`, f_0049c3f0,
    // hands them to f_0044f400 with the angles at +0x2f8).
    Kind { entry: 0x54, draw: 0x0049_c3f0, at: 0x2e0, jump: 200.0, name: "rocket" },
];

#[derive(Clone, Copy)]
struct Track {
    tick: u32,
    previous: [f32; 3],
    current: [f32; 3],
}

thread_local! {
    static TRACKS: RefCell<HashMap<u32, Track>> = RefCell::new(HashMap::new());
    /// Values written for the drawing in progress: (address, shown, the tick's).
    static WRITTEN: RefCell<Vec<(u32, u32, u32)>> = const { RefCell::new(Vec::new()) };
}

fn pointer_ok(p: u32) -> bool {
    (0x40_0000..0x7ff0_0000).contains(&p)
}

fn blend(previous: [f32; 3], current: [f32; 3], fraction: f32) -> [f32; 3] {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
    if f >= 1.0 {
        return current;
    }
    let mut v = [0.0; 3];
    for i in 0..3 {
        v[i] = previous[i] + (current[i] - previous[i]) * f;
    }
    v
}

fn jumped(previous: [f32; 3], current: [f32; 3], limit: f32) -> bool {
    (0..3).any(|i| !((current[i] - previous[i]).abs() <= limit))
}

/// Before the location's drawing: tracks every object of a listed class and, with `blend_now`,
/// sets the values it is drawn from to the blended ones.
pub fn before_draw(tick: u32, fraction: f32, blend_now: bool) {
    let mut seen = Vec::new();
    let mut object = rd32(OBJECTS);
    let mut count = 0;
    TRACKS.with(|tracks| {
        let mut tracks = tracks.borrow_mut();
        WRITTEN.with(|written| {
            let mut written = written.borrow_mut();
            written.clear();
            while pointer_ok(object) && count < 10_000 {
                count += 1;
                let here = object;
                object = rd32(object + NEXT);
                let vtable = rd32(here);
                if rd32(here + ACTIVE) == 0 || !pointer_ok(vtable) {
                    continue;
                }
                let Some(kind) = KINDS.iter().find(|k| rd32(vtable + k.entry) == k.draw) else { continue };
                let at = [here + kind.at, here + kind.at + 4, here + kind.at + 8];
                seen.push(here);
                let now = at.map(|p| f32::from_bits(rd32(p)));
                let t = tracks.entry(here).or_insert(Track { tick, previous: now, current: now });
                if tick == t.tick.wrapping_add(1) {
                    t.previous = t.current;
                    t.current = now;
                } else if !(tick == t.tick && now == t.current) {
                    t.previous = now;
                    t.current = now;
                }
                t.tick = tick;
                if jumped(t.previous, t.current, kind.jump) {
                    t.previous = t.current;
                }
                let shown = if blend_now { blend(t.previous, t.current, fraction) } else { now };
                if crate::state().log_camera {
                    eprintln!(
                        "gorky17: effects: tick {tick} {} obj {here:#x} now {},{},{} shown {},{},{}",
                        kind.name, now[0], now[1], now[2], shown[0], shown[1], shown[2]
                    );
                }
                for i in 0..3 {
                    if shown[i] != now[i] {
                        wr32(at[i], shown[i].to_bits());
                        written.push((at[i], shown[i].to_bits(), now[i].to_bits()));
                    }
                }
            }
        });
        tracks.retain(|k, _| seen.contains(k));
    });
}

/// After the drawing: the tick's values back, where the drawing left ours.
pub fn after_draw() {
    WRITTEN.with(|written| {
        for (address, shown, tick) in written.borrow_mut().drain(..).rev() {
            if rd32(address) == shown {
                wr32(address, tick);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{blend, jumped};

    #[test]
    fn blends_positions() {
        let a = [100.0, -50.0, 0.0];
        let b = [90.0, -48.0, 1.0];
        assert_eq!(blend(a, b, 0.5), [95.0, -49.0, 0.5]);
        assert_eq!(blend(a, b, 1.0), b);
        assert_eq!(blend(a, b, 0.0), a);
        assert_eq!(blend(a, b, f32::NAN), b);
        assert!(!jumped(a, b, 200.0));
        assert!(jumped(a, [400.0, -50.0, 0.0], 200.0));
        assert!(jumped(a, [f32::NAN, 0.0, 0.0], 200.0));
    }
}
