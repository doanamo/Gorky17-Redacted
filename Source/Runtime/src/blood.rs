//! blood.rs: the blood a hit sprays out of a character, remade as a spray of many small drops
//! that fade slowly.
//!
//! **The original:** a hit (`character_hit_blood` f_00491510) makes a ParticleHit (class
//! 0x509b98) with `particle_hit_init` (f_004ccbe0, thiscall, 12 arguments: the wound's point,
//! a point toward the attacker's side, then the character's `blood_particle_count`, `_size`, a spread
//! angle (1.2 π), `blood_vspeed`, `_vspeed_delta`, `blood_speed`, `_speed_delta`, the sprite
//! "RedCircle" and two start counters). It seeds that many particles (usually a handful), all
//! the same size and at the wound, each with a random direction in the 216° fan and one random
//! speed; `particles_update` (f_004cc8b0) then moves them under gravity (0x6d2a98), shrinks them
//! 2% a tick, and on reaching the ground (z 0) turns them into a splat (sprite frame 3) that
//! fades and goes; `particles_draw` (f_004cce20) draws each at the origin + 0.877 × its point.
//! It reads as a few big red circles dropped around the character.
//!
//! **Here:** the original runs unchanged (it calls the game's rand(), which also decides hits,
//! so the game's random sequence stays the same), then its particle array is replaced by a
//! bigger one seeded from our own generator, with the same game settings as the scale:
//! - a jet of small drops out of the wound in a narrow cone around the original's direction
//!   (toward the attacker's side: in ReproBlood.sh the drops land toward the shooter), fast
//!   and rising, which arc down and leave small splats;
//! - a fine mist of tiny drops in a wider cone that shrink away in mid-air within a few ticks
//!   (the particle's shrink counter +0x24 started near its end);
//! - a few heavier drops that fall almost straight down from the wound, the larger splats;
//! - a little spray out of the other side, short-lived.
//!
//! Landed drops stay a second and then fade slowly over ten (`tick_or_draw`: while a
//! ParticleHit ticks and draws, the game's counter end 0x6d2aec and fade start 0x6d2ad4, 40 and
//! 10 ticks, shared by every particle system, are set to 330 and 30 and put back after).
//!
//! Every drop has its own size, speed, angle and start point, so no two hits look the same. The
//! game's tick and draw are the original's, so this changes only the seeding, nothing per frame.
//! `--original-blood` keeps the original particles. Hooks: hooks.txt, `replace` on `particle_hit_init`,
//! `particles_update` and `particles_draw`.

use crate::cpu::{arg, rd32, stdcall_return, wr32, wr8, Cpu};
use crate::{call_guest, state};
use std::cell::Cell;

/// `particle_hit_init` (f_004ccbe0): thiscall, 12 stack arguments (`ret 30h`).
pub const PARTICLE_HIT_INIT: u32 = 0x004c_cbe0;
const ARGS: u32 = 12;
/// The game's allocator and its free (cdecl): operator new (f_00402950), delete (f_004028c0).
const ALLOCATE: u32 = 0x0040_2950;
const FREE: u32 = 0x0040_28c0;
/// Gravity, a vector of three floats added to each particle's velocity every tick.
const GRAVITY: u32 = 0x006d_2a98;
/// The particle counters' end (an int): a landed drop goes when its timer reaches it, a
/// shrinking one when its shrink counter does.
const COUNTER_END: u32 = 0x006d_2aec;
/// Where a landed drop starts to fade (an int): its alpha falls from 1 at this count to 0 at
/// COUNTER_END.
const FADE_FROM: u32 = 0x006d_2ad4;
/// While a ParticleHit ticks and draws, the two are set to ours: a splat stays for a second,
/// then fades slowly over ten (30 ticks a second; the game's are 40 for every particle system).
const SLOW_END: u32 = 330;
const SLOW_FADE_FROM: u32 = 30;

/// `particles_update` (f_004cc8b0, shared by three classes) and `particles_draw` (f_004cce20):
/// thiscall, no arguments.
pub const PARTICLES_UPDATE: u32 = 0x004c_c8b0;
pub const PARTICLES_DRAW: u32 = 0x004c_ce20;
/// ParticleHit's vtable.
const PARTICLE_HIT: u32 = 0x0050_9b98;

/// ParticleHit fields.
const COUNT: u32 = 0x2d0;
const ARRAY: u32 = 0x2e0;
/// A particle: x, y, z +0x0, size +0xc, velocity +0x10, landed timer +0x1c (0 in flight),
/// fade counter +0x20, shrink counter +0x24 (ints), dead +0x28 (byte).
const PARTICLE: u32 = 0x2c;
const P_SIZE: u32 = 0xc;
const P_VELOCITY: u32 = 0x10;
const P_SHRINK: u32 = 0x24;
const P_DEAD: u32 = 0x28;

/// How many drops for each particle of the original (the game's counts are small), at most MAX.
const MULTIPLY: u32 = 7;
const MAX: u32 = 200;

thread_local! {
    /// True while our own call of the original runs: the hook lets it through.
    static CALLING: Cell<bool> = const { Cell::new(false) };
    /// The generator's state; seeded once, it goes on from hit to hit.
    static SEED: Cell<u64> = const { Cell::new(0x9e37_79b9_7f4a_7c15) };
}

/// A small random generator (xorshift64*), ours, so the game's rand() is left alone.
struct Random;
impl Random {
    fn next(&self) -> u64 {
        SEED.with(|s| {
            let mut x = s.get();
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            s.set(x);
            x.wrapping_mul(0x2545_f491_4f6c_dd1d)
        })
    }
    /// Uniform in [0, 1).
    fn unit(&self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// Uniform in [a, b).
    fn range(&self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }
    /// Roughly normal around 0 with spread 1 (the sum of three uniforms), for cones that are
    /// dense in the middle.
    fn normal(&self) -> f32 {
        (self.unit() + self.unit() + self.unit() - 1.5) * 2.0
    }
}

fn f(a: u32) -> f32 {
    f32::from_bits(rd32(a))
}
fn set_f(a: u32, v: f32) {
    wr32(a, v.to_bits());
}

/// `particle_hit_init` has been called. Returns true if our code did the work.
pub fn init(c: &mut Cpu) -> bool {
    if state().original_blood || CALLING.with(|x| x.get()) {
        return false;
    }
    let this = c.ecx;
    let args: Vec<u32> = (0..ARGS).map(|n| arg(c, n)).collect();
    CALLING.with(|x| x.set(true));
    c.ecx = this;
    let result = call_guest(c, PARTICLE_HIT_INIT, &args);
    CALLING.with(|x| x.set(false));
    if result != 0 && rd32(this + ARRAY) != 0 {
        spray(c, this, &args);
    }
    stdcall_return(c, ARGS, result);
    true
}

/// `particles_update` or `particles_draw` has been called. For a ParticleHit, runs it with the
/// slow fade's counter end and fade start, then puts the game's back. Returns true if our code
/// did the work.
pub fn tick_or_draw(c: &mut Cpu, function: u32) -> bool {
    let this = c.ecx;
    if state().original_blood || CALLING.with(|x| x.get()) || rd32(this) != PARTICLE_HIT {
        return false;
    }
    let (end, fade) = (rd32(COUNTER_END), rd32(FADE_FROM));
    wr32(COUNTER_END, SLOW_END);
    wr32(FADE_FROM, SLOW_FADE_FROM);
    CALLING.with(|x| x.set(true));
    call_guest(c, function, &[]);
    CALLING.with(|x| x.set(false));
    wr32(COUNTER_END, end);
    wr32(FADE_FROM, fade);
    c.esp += 4; // a plain `ret`
    true
}

/// Replaces the particles of a ParticleHit just made by the original with our spray.
fn spray(c: &mut Cpu, this: u32, args: &[u32]) {
    let (wound, toward) = (args[0], args[1]);
    let count = args[2] as i32;
    let size = f32::from_bits(args[3]);
    let vspeed = f32::from_bits(args[5]);
    let vspeed_delta = f32::from_bits(args[6]);
    let speed = f32::from_bits(args[7]);
    let speed_delta = f32::from_bits(args[8]);
    if count <= 0 || !(size > 0.0) {
        return;
    }
    let old = rd32(this + ARRAY);
    let n = rd32(this + COUNT);
    // The start height the original gives every particle (the same for all).
    let height = f(old + 8);
    let end = SLOW_END as i32;
    // The original fan's direction on the ground (toward the attacker's side).
    let (dx, dy) = (f(toward) - f(wound), f(toward + 4) - f(wound + 4));
    let heading = dy.atan2(dx);
    // A typical speed and rise of the original's particles.
    let base_speed = (speed + 0.5 * speed_delta).max(0.01);
    let base_rise = (vspeed + 0.5 * vspeed_delta) * base_speed;
    let gravity = [f(GRAVITY), f(GRAVITY + 4), f(GRAVITY + 8)];
    let total = (n * MULTIPLY).clamp(n, MAX);
    if state().trace {
        eprintln!(
            "gorky17: blood: count {count} size {size} spread {} vspeed {vspeed} +{vspeed_delta} speed {speed} +{speed_delta} height {height} end {} fade from {} gravity {gravity:?} heading {heading} -> {total} drops",
            f32::from_bits(args[4]), rd32(COUNTER_END), rd32(FADE_FROM)
        );
    }

    let bytes = total * PARTICLE;
    let array = call_guest(c, ALLOCATE, &[bytes]);
    if array == 0 {
        return;
    }
    crate::cpu::fill(array, bytes, 0);
    let r = Random;
    // Where the wound is, a little different each hit.
    let wound_z = height * r.range(0.85, 1.1);
    for i in 0..total {
        let p = array + i * PARTICLE;
        let kind = r.unit();
        let (sz, spd, rise, spread, back, life);
        if kind < 0.5 {
            // The jet: small, fast, in a narrow cone along the hit, rising.
            sz = size * r.range(0.2, 0.45);
            spd = base_speed * r.range(1.5, 4.2);
            rise = base_rise.abs() * r.range(0.35, 1.1);
            spread = 0.3;
            back = false;
            life = 0;
        } else if kind < 0.8 {
            // Mist: tiny, quick to shrink away, a wider cone.
            sz = size * r.range(0.1, 0.22);
            spd = base_speed * r.range(1.0, 3.5);
            rise = base_rise.abs() * r.range(0.1, 0.9);
            spread = 0.8;
            back = false;
            life = r.range(4.0, 11.0) as i32;
        } else if kind < 0.9 {
            // Spray out of the other side (away from the attacker): few, small, short.
            sz = size * r.range(0.12, 0.26);
            spd = base_speed * r.range(0.8, 2.2);
            rise = base_rise.abs() * r.range(0.2, 0.8);
            spread = 0.5;
            back = true;
            life = r.range(6.0, 14.0) as i32;
        } else {
            // Heavy drops: bigger, slow, falling near the wound.
            sz = size * r.range(0.4, 0.65);
            spd = base_speed * r.range(0.2, 0.9);
            rise = base_rise.abs() * r.range(0.0, 0.5);
            spread = 1.4;
            back = false;
            life = 0;
        }
        let angle = heading + if back { std::f32::consts::PI } else { 0.0 } + spread * r.normal();
        set_f(p, r.range(-0.15, 0.15) * size);
        set_f(p + 4, r.range(-0.15, 0.15) * size);
        set_f(p + 8, wound_z + r.range(-0.2, 0.2) * size);
        set_f(p + P_SIZE, sz);
        set_f(p + P_VELOCITY, spd * angle.cos());
        set_f(p + P_VELOCITY + 4, spd * angle.sin());
        set_f(p + P_VELOCITY + 8, rise);
        if life > 0 && end > life {
            wr32(p + P_SHRINK, (end - life) as u32);
        }
        wr8(p + P_DEAD, 0);
    }
    wr32(this + ARRAY, array);
    wr32(this + COUNT, total);
    call_guest(c, FREE, &[old]);
}
