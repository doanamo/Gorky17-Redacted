//! models/reshape.rs: points of the game's models moved where the smoothing makes a shape of them that
//! the angular model did not have (`Runtime/Models.md`, "Points moved for the smoothing").
//!
//! They are moved in the loaded model, as modelled, before the game poses it: the pose, the normals
//! and light, the shadows and the smoothing all follow. Only while models are smoothed: else, and in
//! the original's look, they are put back.

use super::{QuickMap, model_name};
use bridge::models::{Model, ModelPart};
use bridge::{Place, place};
use std::cell::RefCell;

/// A part of a model with points to move.
struct Shape {
    /// The start of the model's name.
    model: &'static str,
    /// The part's name.
    part: &'static str,
    points: &'static [Moved],
}

/// A point moved forward or back (z, forward in a person's model).
struct Moved {
    /// Its number in the part.
    point: u32,
    /// Its place as modelled: a point elsewhere is another model's, and left alone.
    modelled: [f32; 3],
    z: f32,
}

/// Joan McFadden's bust: a few points far in front of the flat of her chest, which the smoothing,
/// passing through them, rounded into two domes. About a third of their height is left.
const SHAPES: [Shape; 1] = [Shape {
    model: "mac_fadden",
    part: "cialo",
    points: &[
        Moved { point: 92, modelled: [1.488939, 18.876318, 3.007983], z: 2.25 },
        Moved { point: 311, modelled: [-1.993279, 18.989092, 2.656846], z: 2.15 },
        Moved { point: 238, modelled: [0.19144, 18.98178, 2.583881], z: 2.1 },
        Moved { point: 447, modelled: [-0.648786, 19.011265, 2.49854], z: 2.08 },
        Moved { point: 237, modelled: [-0.181523, 19.089369, 2.097292], z: 1.95 },
        Moved { point: 239, modelled: [1.013931, 18.123455, 2.434217], z: 2.0 },
        Moved { point: 448, modelled: [-1.47344, 18.200071, 2.177758], z: 1.92 },
        Moved { point: 91, modelled: [2.082882, 18.557306, 1.978628], z: 1.8 },
    ],
}];

thread_local! {
    /// Per model of the location, its part in `SHAPES` (None: not there).
    static PARTS: RefCell<QuickMap<Place, Option<(ModelPart, &'static Shape)>>> = RefCell::new(QuickMap::default());
}

/// A location was loaded: another model may lie where one was.
pub fn new_location() {
    PARTS.with_borrow_mut(|p| p.clear());
}

/// Before a model is drawn: its points moved, or put back.
pub fn apply(model: Model) {
    let Some((part, shape)) = PARTS.with_borrow_mut(|p| *p.entry(place(model)).or_insert_with(|| find(model))) else { return };
    let moved = crate::state().smooth_models && crate::state().direct3d;
    let Some(rest) = part.rest().get_checked() else { return };
    let z_of = |m: &Moved| if moved { m.z } else { m.modelled[2] };
    if shape.points.iter().all(|m| rest.point(m.point).z().get() == z_of(m)) {
        return;
    }
    let known = |m: &Moved| {
        let [x, y, z] = rest.point(m.point).coordinates().map(|c| c.get());
        near(x, m.modelled[0]) && near(y, m.modelled[1]) && (near(z, m.modelled[2]) || z == m.z)
    };
    if shape.points.iter().all(known) {
        shape.points.iter().for_each(|m| rest.point(m.point).z().set(z_of(m)));
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn find(model: Model) -> Option<(ModelPart, &'static Shape)> {
    let name = model_name(Some(model));
    let shape = SHAPES.iter().find(|s| name.starts_with(s.model))?;
    let parts = model.parts().get_checked()?;
    let part = (0..model.part_count().get().min(64)).map(|i| parts.part(i)).find(|p| p.name().to_string_lossy() == shape.part)?;
    let there = shape.points.iter().all(|m| m.point < part.point_count().get());
    if crate::state().log_smooth {
        eprintln!("gorky17: smooth: model {name:?} has points moved in {:?}: {}", shape.part, if there { "yes" } else { "no, too few points" });
    }
    there.then_some((part, shape))
}
