//! blood.rs: the blood a hit sprays out of a character, remade as a spray of many small drops
//! that fade slowly.
//!
//! **The original:** a hit (`character_hit_blood` f_00491510) makes a ParticleHit with
//! `particle_hit_init` (f_004ccbe0, 12 arguments: the wound's point,
//! a point toward the attacker's side, then the character's `blood_particle_count`, `_size`, a spread
//! angle (1.2 π), `blood_vspeed`, `_vspeed_delta`, `blood_speed`, `_speed_delta`, the sprite
//! "RedCircle" and two start counters). It seeds that many particles (usually a handful), all
//! the same size and at the wound, each with a random direction in the 216° fan and one random
//! speed; `particles_update` (f_004cc8b0) then moves them under gravity, shrinks them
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
//!   (the particle's shrink counter started near its end);
//! - a few heavier drops that fall almost straight down from the wound, the larger splats;
//! - a little spray out of the other side, short-lived.
//!
//! Landed drops stay two seconds and then fade slowly over twenty (`tick_or_draw`: while a
//! ParticleHit ticks and draws, the game's particle counter end and fade start, 40 and 10 ticks,
//! shared by every particle system, are set to 660 and 60 and put back after).
//!
//! Every drop has its own size, speed, angle and start point, so no two hits look the same. The
//! game's tick and draw are the original's; besides the seeding, only a landed drop's sprite
//! frame changes (`drop_frame`: a solid blob, not the splat with a rim that rang each small drop).
//!
//! **Draw order:** the location's late pass draws its objects from the list's head, where every
//! new object goes, so a hit's blood drew over whatever came after it (a later hit's damage
//! number, the turn text, a rocket's explosion), which the long-lived splats made plain. Before
//! each frame's draw the ParticleHits are moved to the list's head (`draw_order`); the other
//! objects keep their order.
//!
//! `--no-blood-mist` keeps the original particles and order. Hooks: `particle_hit_init`,
//! `particles_update`, `particles_draw`, and `draw_screen` for the order;
//! `smoke_trail_draw`, as a rocket's trail is ordered with the blood.

use crate::state;
use bridge::Flow;
use bridge::effects::{
    GRAVITY, PARTICLE_COUNTER_END, PARTICLE_FADE_FROM, ParticleBlock, Particles, particle_hit_init, particles_draw, particles_update, smoke_trail_draw,
};
use bridge::sprites::sprite_batch_flush;
use bridge::world::{self, Point, WorldObject};
use std::cell::Cell;

/// While a ParticleHit ticks and draws, the game's particle counter end and fade start are set
/// to ours: a splat stays for two seconds, then fades slowly over twenty (30 ticks a second; the
/// game's are 40 and 10 for every particle system).
const SLOW_END: i32 = 660;
const SLOW_FADE_FROM: i32 = 60;

/// How many drops for each particle of the original (the game's counts are small), at most MAX.
const MULTIPLY: u32 = 7;
const MAX: u32 = 200;

/// The sprite frame `particles_draw` gives a landed drop (a splat with a rim).
const LANDED_FRAME: u32 = 3;

thread_local! {
    /// The generator's state; seeded once, it goes on from hit to hit.
    static SEED: Cell<u64> = const { Cell::new(0x9e37_79b9_7f4a_7c15) };
    /// A hit's drops are being drawn (`draw`).
    static DRAWING: Cell<bool> = const { Cell::new(false) };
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

/// The settings of a hit, as `particle_hit_init` gets them.
#[derive(Clone, Copy)]
struct Hit {
    wound: Point,
    toward: Point,
    count: i32,
    size: f32,
    spread: f32,
    vspeed: f32,
    vspeed_delta: f32,
    speed: f32,
    speed_delta: f32,
}

/// Hook on `particle_hit_init`: the original, then our spray in place of its particles.
pub fn init(
    this: Particles,
    wound: Point,
    toward: Point,
    count: i32,
    size: f32,
    spread: f32,
    vspeed: f32,
    vspeed_delta: f32,
    speed: f32,
    speed_delta: f32,
    sprite: u32,
    first_counter: u32,
    second_counter: u32,
) -> Flow<u32> {
    if state().original_blood {
        return Flow::RunOriginal;
    }
    let result = particle_hit_init::original(
        this, wound, toward, count, size, spread, vspeed, vspeed_delta, speed, speed_delta, sprite, first_counter, second_counter,
    );
    if result != 0 {
        spray(this, &Hit { wound, toward, count, size, spread, vspeed, vspeed_delta, speed, speed_delta });
    }
    Flow::Done(result)
}

/// Hook on `particles_update` and `particles_draw`: for a ParticleHit, the original with the
/// slow fade's counter end and fade start, then the game's put back.
fn tick_or_draw(this: Particles, original: fn(Particles) -> u32) -> Flow<u32> {
    if state().original_blood || !this.is_hit() {
        return Flow::RunOriginal;
    }
    let (end, fade) = (PARTICLE_COUNTER_END.get(), PARTICLE_FADE_FROM.get());
    PARTICLE_COUNTER_END.set(SLOW_END);
    PARTICLE_FADE_FROM.set(SLOW_FADE_FROM);
    let result = original(this);
    PARTICLE_COUNTER_END.set(end);
    PARTICLE_FADE_FROM.set(fade);
    Flow::Done(result)
}

/// Hook on `particles_update`.
pub fn tick(this: Particles) -> Flow<u32> {
    tick_or_draw(this, particles_update::original)
}

/// Hook on `particles_draw`; a hit's last drop is drawn at once rather than left queued in the
/// sprite batch, where it would be drawn over the next object.
pub fn draw(this: Particles) -> Flow<u32> {
    // The drops lie on the ground, under the ground mist, though they are drawn after it.
    let flow = crate::render::mist::in_layer(crate::render::mist::Layer::Under, || {
        let flow = tick_or_draw(this, |p| {
            DRAWING.with(|d| d.set(true));
            let result = particles_draw::original(p);
            DRAWING.with(|d| d.set(false));
            result
        });
        if matches!(flow, Flow::Done(_)) {
            sprite_batch_flush();
        }
        flow
    });
    if matches!(flow, Flow::Done(_)) {
        crate::render::fire::beneath_drawn(Some(bridge::place(this)));
    }
    flow
}

/// The frame a hit's drop is drawn with (from the hook on `sprite_draw_world`). The game draws a
/// drop in flight with "RedCircle"'s frame 1 or 2 (solid blobs) and a landed one with frame 3,
/// a splat whose alpha thins halfway out and thickens again at its edge, a rim meant for the
/// original's few large splats: on our small drops it shows as a ring around each, like an
/// outline. A landed drop takes a blob frame instead, chosen by where it lies (it stays put).
pub fn drop_frame(frame: u32, point: Option<Point>) -> u32 {
    if frame != LANDED_FRAME || !DRAWING.with(|d| d.get()) {
        return frame;
    }
    let Some(p) = point else { return frame };
    let bits = p.x().get().to_bits() ^ p.y().get().to_bits().rotate_left(16);
    1 + (bits.wrapping_mul(0x9e37_79b9) >> 31)
}

/// Before each frame's draw (`draw_screen`, outside every walk of the object list): the hits'
/// blood to the head of the location's objects, so the late pass draws it first and the effects,
/// texts and fading bodies made after the hit over it.
pub fn draw_order() {
    if !state().original_blood {
        world::objects_to_front(beneath);
    }
}

/// What the late pass draws first (`draw_order`), under the volumetric fires (fire.rs): the blood of hits, and once a
/// rocket explodes in one of those its smoke trail, which ends there. (Not before: the objects are ticked in this
/// order too, and ahead of its rocket a trail lives a tick longer.)
pub fn beneath(object: WorldObject) -> bool {
    object.as_particle_hit().is_some() || crate::render::fire_burst::any() && object.is_smoke_trail()
}

/// Hook on `smoke_trail_draw`: its last puff is drawn at once, as a hit's last drop (`draw`).
pub fn draw_trail(trail: WorldObject) -> Flow<()> {
    if state().original_blood {
        return Flow::RunOriginal;
    }
    smoke_trail_draw::original(trail);
    sprite_batch_flush();
    crate::render::fire::beneath_drawn(Some(bridge::place(trail)));
    Flow::Done(())
}

/// Before a text is drawn (`draw_menu_text`): the sprite still queued in the batch is drawn
/// first, so it cannot cover the text (an explosion's over a damage number made after it).
pub fn before_text() {
    if !state().original_blood {
        sprite_batch_flush();
    }
}

/// Replaces the particles of a ParticleHit just made by the original with our spray.
fn spray(this: Particles, hit: &Hit) {
    let Hit { wound, toward, count, size, spread, vspeed, vspeed_delta, speed, speed_delta } = *hit;
    if count <= 0 || !(size > 0.0) {
        return;
    }
    let Some(old) = this.block().get() else { return };
    let n = this.count().get();
    // The start height the original gives every particle (the same for all).
    let height = old.particle(0).position().z().get();
    let end = SLOW_END;
    // The original fan's direction on the ground (toward the attacker's side).
    let (dx, dy) = (toward.x().get() - wound.x().get(), toward.y().get() - wound.y().get());
    let heading = dy.atan2(dx);
    // A typical speed and rise of the original's particles.
    let base_speed = (speed + 0.5 * speed_delta).max(0.01);
    let base_rise = (vspeed + 0.5 * vspeed_delta) * base_speed;
    let gravity = GRAVITY.coordinates().map(|v| v.get());
    let total = (n * MULTIPLY).clamp(n, MAX);
    if state().trace_game {
        eprintln!(
            "gorky17: blood: count {count} size {size} spread {spread} vspeed {vspeed} +{vspeed_delta} speed {speed} +{speed_delta} height {height} end {} fade from {} gravity {gravity:?} heading {heading} -> {total} drops",
            PARTICLE_COUNTER_END.get(),
            PARTICLE_FADE_FROM.get()
        );
    }

    let Some(block) = ParticleBlock::allocate(total) else { return };
    let r = Random;
    // Where the wound is, a little different each hit.
    let wound_z = height * r.range(0.85, 1.1);
    for i in 0..total {
        let p = block.particle(i);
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
        let position = p.position();
        position.x().set(r.range(-0.15, 0.15) * size);
        position.y().set(r.range(-0.15, 0.15) * size);
        position.z().set(wound_z + r.range(-0.2, 0.2) * size);
        p.size().set(sz);
        let velocity = p.velocity();
        velocity.x().set(spd * angle.cos());
        velocity.y().set(spd * angle.sin());
        velocity.z().set(rise);
        if life > 0 && end > life {
            p.shrink().set(end - life);
        }
        p.dead().set(false);
    }
    this.block().set(Some(block));
    this.count().set(total);
    old.free();
}

