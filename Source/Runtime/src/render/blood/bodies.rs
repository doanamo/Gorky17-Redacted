//! bodies.rs: how much blood a hit spills from whom: from a creature by how large its body is, from a
//! person half of what a creature as large spills (`Runtime/Blood.md`, "How much").
//!
//! A body is measured where the game draws it: the volume within its model's faces, which is the
//! same in every pose and from every side. Each model once in a location.

use std::cell::RefCell;

use bridge::characters::Character;
use bridge::models::{DRAWN_PART, MESH_TRANSFORM, MeshFaces, Model, ModelPart, WORLD_TRANSFORM};

use crate::render::fire::{Vector, cross, is_person};
use crate::render::shadows::map::{point_values, transform_values};

/// The volume of the model of a man, Sullivan (m³; with his clothes and gear, and broader than life).
const MAN: f32 = 0.135;
/// What a person spills.
const PERSON: f32 = 0.5;
/// The least and the most a creature spills.
const LEAST: f32 = 0.25;
const MOST: f32 = 1.75;

/// A model as drawn since the location was loaded: the volume within each of its parts (m³).
struct Body {
    model: Model,
    parts: Vec<(ModelPart, f32)>,
}

thread_local! {
    static BODIES: RefCell<Vec<Body>> = const { RefCell::new(Vec::new()) };
}

/// A location was loaded: its models may lie where others did.
pub fn new_location() {
    BODIES.with_borrow_mut(Vec::clear);
}

/// From the hook on the mesh faces routines (hooks.rs), after scenery_light.rs has noted the part.
pub fn note_part(faces: Option<MeshFaces>, count: i32) {
    if !(1..=100_000).contains(&count) || !super::wanted() {
        return;
    }
    let (Some(who), Some(faces), Some(part)) = (crate::render::scenery_light::body_part(), faces, DRAWN_PART.get_checked()) else { return };
    let Some(model) = who.model().get_checked() else { return };
    BODIES.with_borrow_mut(|bodies| {
        let n = bodies.iter().position(|b| b.model == model).unwrap_or_else(|| {
            bodies.push(Body { model, parts: Vec::new() });
            bodies.len() - 1
        });
        let parts = &mut bodies[n].parts;
        if parts.iter().all(|p| p.0 != part) {
            parts.push((part, measured(faces, count as u32).unwrap_or(0.0)));
        }
    });
}

/// The volume (m³) within a mesh's faces.
fn measured(faces: MeshFaces, count: u32) -> Option<f32> {
    let corner = |i: u32, k: u32| Some(point_values(faces.face(i).vertex(k).get_checked()?.position().get_checked()?));
    let faces: Vec<[Vector; 3]> = (0..count).map(|i| Some([corner(i, 0)?, corner(i, 1)?, corner(i, 2)?])).collect::<Option<_>>()?;
    // The model's own scale: what is left of its matrix without the camera's.
    let whole = |t| {
        let m = transform_values(t).0;
        dot([m[0], m[1], m[2]], cross([m[3], m[4], m[5]], [m[6], m[7], m[8]]))
    };
    let scale = (whole(MESH_TRANSFORM) / whole(WORLD_TRANSFORM)).abs() / super::metre().powi(3);
    Some(within(&faces) * scale).filter(|v| v.is_finite())
}

/// The volume within faces that all turn the same way round, by the pyramids from them to the origin.
/// Below 0 for the other way round.
fn within(faces: &[[Vector; 3]]) -> f32 {
    faces.iter().map(|&[a, b, c]| dot(a, cross(b, c))).sum::<f32>() / 6.0
}

fn dot(a: Vector, b: Vector) -> f32 {
    (0..3).map(|k| a[k] * b[k]).sum()
}

/// How much blood a hit on `who` spills: 1 for a creature as large as a man, and for one never drawn.
pub fn much(who: Character) -> f32 {
    if is_person(who) {
        return PERSON;
    }
    let volume = BODIES.with_borrow(|bodies| {
        let model = who.model().get_checked()?;
        bodies.iter().find(|b| b.model == model).map(|b| b.parts.iter().map(|p| p.1).sum::<f32>().abs())
    });
    let much = volume.filter(|v| *v > 0.0).map_or(1.0, spills);
    if crate::state().log_fire {
        eprintln!("gorky17: blood: {} of {:.3} m3 spills {much:.2}", who.object().name_text(), volume.unwrap_or(0.0));
    }
    much
}

/// What a creature of a volume (m³) spills. By the root of it, between how tall it is and how much it
/// weighs: by the weight, the largest would flood the ground.
fn spills(volume: f32) -> f32 {
    (volume / MAN).sqrt().clamp(LEAST, MOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_body_has_its_volume_wherever_it_stands() {
        // A box of 1 × 2 × 3: two triangles a side, all the same way round.
        let corner = |n: usize, by: f32| [(n & 1) as f32 + by, (n >> 1 & 1) as f32 * 2.0 - by, (n >> 2 & 1) as f32 * 3.0 + by];
        let sides = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        for by in [0.0, 5.0] {
            let faces: Vec<_> = sides.iter().flat_map(|s| [[s[0], s[1], s[2]], [s[0], s[2], s[3]]]).map(|f| f.map(|n| corner(n, by))).collect();
            assert!((within(&faces).abs() - 6.0).abs() < 1e-2, "{}", within(&faces));
        }
    }

    #[test]
    fn the_larger_a_creature_the_more_it_spills() {
        assert_eq!(spills(MAN), 1.0);
        // A hound, a sphinx, a Garcia.
        let some = [0.034, 0.106, 0.489].map(spills);
        assert!(LEAST < some[0] && some[0] < some[1] && some[1] < 1.0 && some[2] > 1.5, "{some:?}");
        assert_eq!([0.0001, 100.0].map(spills), [LEAST, MOST]);
    }
}
