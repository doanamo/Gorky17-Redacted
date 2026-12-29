//! shock_light.rs: the light a character gives off while a stun gun's current runs over it, small and blue, on the
//! ground, the mist and who stands near.
//!
//! **The original:** the current (`DRAW_ELECTRIFIED`, game/motion/shock_fade.rs) glows on the body and lights nothing. It is
//! drawn with the body, before the frame's glowing draws are gathered (lights.rs), so it makes no light there either.
//!
//! **Here:** one light within each shocked body, as long as the current and fading with it. The body itself takes
//! none of it (`Light::shocked`): the current already lies over it, and its limbs would blaze from the inside.
//!
//! As all lights of attacks, on the scenery and the bodies with `--effect-lights`, in the mist with `--ground-mist`
//! (Runtime/Light.md, "Light from attacks and fire").

use bridge::characters::{Character, DRAW_ELECTRIFIED};
use bridge::world::objects;

use crate::game::motion::shock_fade;
use crate::render::fire::Ways;
use crate::render::fire_burst::{tall, world_of};
use crate::render::lights::{self, Flash};
use crate::render::shadows::map::{corners_of, to_picture};

/// Its light: the colour and strength (as a `Light`'s), and how far it reaches in the mist (game pixels at the ground).
const LIGHT: [f32; 3] = [0.30, 0.52, 1.0];
const BRIGHT: f32 = 1.9;
const REACH: f32 = 26.0;
/// How much of it comes and goes as the current crackles.
const CRACKLES: f32 = 0.16;
/// How high the middle of a body is whose triangles are not known (no shadow maps), in a man's heights.
const MIDDLE: f32 = 0.35;
/// More objects than a location ever holds.
const MOST_OBJECTS: usize = 10_000;

/// The shocked characters' light, as lights of this frame (lights.rs, `pass`).
pub fn light() {
    let now = crate::state().frame_time().as_secs_f64();
    for (who, object) in objects(MOST_OBJECTS).filter_map(|o| Some((o.as_character()?, o))) {
        if who.draw_state().get() != DRAW_ELECTRIFIED || who.away().get() != 0 {
            continue;
        }
        let strength = BRIGHT * shock_fade::brightness(who) * crackle(now);
        if strength > 0.01 && let Some([x, y, z]) = middle(&corners_of(object)).map(to_picture).or_else(|| over_feet(who)) {
            lights::flash(Flash { at: [x, y], z, colour: LIGHT.map(|c| c * strength), reach: REACH, shot: false, shocked: Some(object) });
        }
    }
}

/// How bright the current is at a moment, up to 1: quick and uneven, but never dark.
fn crackle(now: f64) -> f32 {
    1.0 - CRACKLES * (0.5 + 0.5 * ((now * 47.0).sin() * (now * 17.3).cos()) as f32)
}

/// The middle of a body's `corners`.
fn middle(corners: &[[f32; 3]]) -> Option<[f32; 3]> {
    let n = corners.len() as f32;
    (n > 0.0).then(|| corners.iter().fold([0.0; 3], |m, p| std::array::from_fn(|k| m[k] + p[k] / n)))
}

/// About where the middle of a body is, by its feet: on screen and its depth.
fn over_feet(who: Character) -> Option<[f32; 3]> {
    let [x, y, z] = world_of([who.x().get_checked()?.get(), who.y().get_checked()?.get(), who.z().get_checked()?.get()]);
    Ways::now()?.screen([x, y + MIDDLE * tall(), z])
}
