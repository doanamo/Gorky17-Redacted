//! gun_height.rs: the heroes' flamethrower flame and Ion Rifle beam start at the gun. Off:
//! `--no-fix-weapon-effects`.
//!
//! **The original** (`Runtime/Motion.md`, "Shots from the gun"): both shots start at a fixed height
//! above the shooter's feet (the tuning variables attack_flameth_start_level and
//! attack_ion_start_level times the battle's world scale), while the shooter's model is drawn
//! taller or shorter than that scale says (a battle's camera aspectRatio stretches it), so the
//! shot misses the muzzle by a different amount in each battle; Lucky's critical-hit zoom doubles
//! it on screen. The flame's first particle also starts a fixed reach (scaled like the model)
//! ahead of the feet, beyond the muzzle.
//!
//! **The hooks:** for a hero, the height comes from the model's "two_hands" attachment in the
//! pose of the moment (`Character::attachment_point`, which follows the drawing):
//! - `ion_beam_create`: the beam (which keeps only its origin's height) at the hands' height.
//! - `hand_stream_update`: the original tick, then each particle it started, and the stream's
//!   mouth, moved to the flamethrower's muzzle: FLAME_HEIGHT of the way from the feet to the
//!   hands (the barrels hang below the grip) and FLAME_REACH of its reach from the origin. The
//!   stream's origin and direction stay the game's, so its aim does not change.
//! An enemy's stream or beam keeps the original's place. Prints `gorky17: gun height: KIND z
//! FROM -> TO` once a shot.

use bridge::characters::Character;
use bridge::effects::HandStream;
use bridge::world::{Point, WorldObject};
use bridge::Flow;

/// The flamethrower's muzzle: this share of the way from the feet up to the hands, and this
/// share of the original's reach ahead of the feet (fitted on side and front views of
/// Sullivan's shots in two battles of different scale and aspect).
const FLAME_HEIGHT: f32 = 0.88;
const FLAME_REACH: f32 = 0.8;

/// A hero attacker as a character, while the fix is on.
fn hero(attacker: Option<WorldObject>) -> Option<Character> {
    if !crate::state().shots_from_the_gun {
        return None;
    }
    attacker.filter(|a| a.is_hero_class()).and_then(|a| a.as_character())
}

/// The height `share` of the way from the character's feet up to its hands.
fn height(c: Character, share: f32) -> Option<f32> {
    let feet = c.z().get_checked()?.get();
    let [_, _, hands] = c.attachment_point(b"two_hands")?;
    Some(feet + share * (hands - feet))
}

/// Hook on `hand_stream_update`: the original, then the particles it started (and its mouth)
/// moved to the flamethrower's muzzle.
pub fn stream_tick(this: HandStream) -> Flow<()> {
    let before = this.count().get();
    bridge::effects::hand_stream_update::original(this);
    let Some(c) = hero(this.attacker().get()).filter(|_| this.from_attachments().get() == 0) else {
        return Flow::Done(());
    };
    let Some(z) = height(c, FLAME_HEIGHT) else {
        return Flow::Done(());
    };
    let origin = this.origin();
    let [ox, oy] = [origin.x().get(), origin.y().get()];
    let to_muzzle = |p: Point| {
        p.x().set(ox + FLAME_REACH * (p.x().get() - ox));
        p.y().set(oy + FLAME_REACH * (p.y().get() - oy));
        p.z().set(z);
    };
    if before == 0 && this.count().get() > 0 {
        eprintln!("gorky17: gun height: flame z {:.1} -> {z:.1}", this.particle(0).position().z().get());
    }
    for i in before..this.count().get() {
        to_muzzle(this.particle(i).position());
    }
    if let Some(mouth) = this.mouth().get() {
        to_muzzle(mouth.point());
    }
    Flow::Done(())
}

/// Hook on `ion_beam_create`: the beam's height (it keeps only its origin's) at the hands'.
pub fn ion(origin: Point, _: u32, _: u32, attacker: Option<WorldObject>, _: u32) -> Flow<()> {
    if let Some(z) = hero(attacker).and_then(|c| height(c, 1.0)) {
        eprintln!("gorky17: gun height: ion z {:.1} -> {z:.1}", origin.z().get());
        origin.z().set(z);
    }
    Flow::RunOriginal
}
