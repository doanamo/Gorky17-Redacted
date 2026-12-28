//! blood.rs: where the game sprays a hit's blood, the port's liquid blood (render/blood.rs) in
//! place of its particles.
//!
//! **The original:** a hit (`character_hit_blood` f_00491510) makes a ParticleHit with
//! `particle_hit_init` (f_004ccbe0, 12 arguments: the wound's point,
//! a point toward the attacker's side, then `blood_particle_count`, `_size`, a spread
//! angle (1.2 π), `blood_vspeed`, `_vspeed_delta`, `blood_speed`, `_speed_delta`, the sprite
//! "RedCircle" and two start counters). It seeds that many particles (usually a handful), all
//! the same size and at the wound, each with a random direction in the 216° fan and one random
//! speed; `particles_update` (f_004cc8b0) then moves them under gravity, shrinks them
//! 2% a tick, and on reaching the ground (z 0) turns them into a splat (sprite frame 3) that
//! fades and goes; `particles_draw` (f_004cce20) draws each at the origin + its point,
//! scaled as the location's characters are (`DRAWN_AT`).
//! It reads as a few big red circles dropped around the character.
//!
//! **Here:** the original runs unchanged (it calls the game's rand(), which also decides hits,
//! so the game's random sequence stays the same) and its particles live out their time, but
//! they are not drawn: the wound, the way of the hit and who is hit (`render::blood::bodies`) start the liquid blood. Where
//! that can't be shown (`render::blood::wanted`) the game's own blood is.
//!
//! **Draw order:** the location's late pass draws its objects from the list's head, where every
//! new object goes, so a hit's blood drew over whatever came after it (a later hit's damage
//! number, the turn text, a rocket's explosion). Before each frame's draw the ParticleHits are
//! moved to the list's head (`draw_order`); the other objects keep their order.
//!
//! `--no-fluid-blood` keeps the original particles and order. Hooks: `character_hit_blood`,
//! `particle_hit_init`, `particles_draw`, and `draw_screen` for the order;
//! `smoke_trail_draw`, as a missile's trail is ordered with the blood.

use crate::render::fire_burst::world;
use crate::state;
use bridge::Flow;
use bridge::characters::{CHARACTER_SCALE, Character};
use bridge::effects::{Particles, character_hit_blood, particle_hit_init, particles_draw, smoke_trail_draw};
use bridge::items::Item;
use bridge::sprites::sprite_batch_flush;
use bridge::world::{self, Point, WorldObject};
use std::cell::{Cell, RefCell};

/// The original's particle count for the usual hit.
const USUAL: f32 = 15.0;
/// How far from its origin `particles_draw` puts a particle, of its point, for each of the location's `CHARACTER_SCALE`.
const DRAWN_AT: f32 = 5.848;
/// The most ParticleHits remembered; the game's are gone within two seconds.
const MOST: usize = 64;

thread_local! {
    /// The ParticleHits the liquid blood stands for.
    static OURS: RefCell<Vec<Particles>> = const { RefCell::new(Vec::new()) };
    /// Whose blood `character_hit_blood` is spraying.
    static VICTIM: Cell<Option<Character>> = const { Cell::new(None) };
}

/// Hook on `character_hit_blood`: notes who is hit, for `init`.
pub fn hit(this: Character, damage: i32, weapon: Option<Item>, attacker: Option<Character>) -> Flow<()> {
    VICTIM.set(Some(this));
    character_hit_blood::original(this, damage, weapon, attacker);
    VICTIM.set(None);
    Flow::Done(())
}

/// Hook on `particle_hit_init`: the original, then the liquid blood of the same hit.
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
    // (A new object may lie where an old one did.)
    OURS.with_borrow_mut(|o| o.retain(|p| *p != this));
    if !crate::render::blood::wanted() {
        return Flow::RunOriginal;
    }
    // The points may lie on the caller's stack: read before the original runs.
    let (from, side) = (world(wound), world(toward));
    let result = particle_hit_init::original(
        this, wound, toward, count, size, spread, vspeed, vspeed_delta, speed, speed_delta, sprite, first_counter, second_counter,
    );
    let Some(block) = this.block().get().filter(|_| result != 0 && count > 0) else { return Flow::Done(result) };
    // The wound's height, the same for all the original's particles.
    let high = block.particle(0).position().z().get() * DRAWN_AT * CHARACTER_SCALE.get();
    if state().trace_game {
        eprintln!("gorky17: blood: count {count} size {size} spread {spread} vspeed {vspeed} +{vspeed_delta} speed {speed} +{speed_delta} height {high}");
    }
    let much = (count as f32 / USUAL).clamp(0.3, 2.0) * VICTIM.get().map_or(1.0, crate::render::blood::bodies::much);
    if crate::render::blood::hit(from, high, side, much) {
        OURS.with_borrow_mut(|o| {
            if o.len() >= MOST {
                o.remove(0);
            }
            o.push(this);
        });
    }
    Flow::Done(result)
}

/// Hook on `particles_draw`: nothing where the liquid blood stands for a hit's particles. The
/// game's own last drop is drawn at once rather than left queued in the
/// sprite batch, where it would be drawn over the next object.
pub fn draw(this: Particles) -> Flow<u32> {
    if state().original_blood || !this.is_hit() {
        return Flow::RunOriginal;
    }
    let result = if OURS.with_borrow(|o| o.contains(&this)) {
        1
    } else {
        let result = particles_draw::original(this);
        sprite_batch_flush();
        result
    };
    crate::render::fire::beneath_drawn(Some(bridge::place(this)));
    Flow::Done(result)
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

/// Hook on `smoke_trail_draw`: its last puff is drawn at once, as a hit's last drop (`draw`); none of it where
/// the simulated smoke stands for it (rocket_trail.rs, smoke_cloud.rs).
pub fn draw_trail(trail: WorldObject) -> Flow<()> {
    let ours = crate::render::rocket_trail::stands_for(trail) || crate::render::smoke_cloud::stands_for(trail);
    if state().original_blood {
        return if ours { Flow::Done(()) } else { Flow::RunOriginal };
    }
    if !ours {
        smoke_trail_draw::original(trail);
    }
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
