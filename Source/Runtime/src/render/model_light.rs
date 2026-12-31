//! The light on the models worked out at each pixel (model_light.metal; `Runtime/Light.md`, "Light at each pixel"): the
//! game lights only a model's corners, nearly evenly, so its bodies look flat. `--no-model-light`: the
//! game's alone. Also what the shader needs for the place's colour (`--no-place-colour`) and the materials
//! (`--no-model-materials`, render/materials.rs).
//!
//! **The viewer's axes** (`View`): right, up and toward the viewer, in the world's lengths. A battle's camera
//! stretches its space unlike along its axes, and a walk's flattens it, so angles mean nothing in it; the world's
//! are right in both. Right and up are what moves a point right and up on the screen, and toward the
//! viewer is what moves it nowhere: along the ray through the object drawn, which with perspective leans
//! the further the object is from the middle of the projection (a battle's reaches far beyond the screen).

use crate::render::fire::Ways;
use crate::render::renderer::{Vector4, Vertex};
use crate::render::shadows::map::Light as Shadowing;
use bridge::models::{MESH_TRANSFORM, VIEW_TRANSFORM};

/// The way to the light where the shadows' is unknown: above, a little left of the viewer.
const LIGHT: [f32; 3] = [-0.45, 0.75, 0.5];
/// How far around a point limbs and gear darken it, in the models' own lengths (a person is about 27 tall in them; the
/// world's differ from location to location): an eighth of a person's height.
const REACH: f32 = 3.2;
const PERSON: f32 = 27.0;
/// How many lights of attacks and fire fall on a body at once (model_light.metal's too), and how far beside its feet (metres) one goes from
/// being within it to being on a side of it.
const SHINES: usize = 3;
const WITHIN: (f32, f32) = (0.3, 0.8);

/// How the camera shows the world.
#[derive(Clone, Copy)]
pub struct View {
    /// The viewer's axes in the world.
    pub axes: [[f32; 3]; 3],
    /// In those axes what a game pixel right, one down and one of depth are; with `perspective` the first two times the depth.
    steps: [[f32; 3]; 3],
    perspective: bool,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: [f32; 3]) -> Option<[f32; 3]> {
    let l = dot(v, v).sqrt();
    (l > 1e-9).then(|| v.map(|x| x / l))
}

impl View {
    pub fn now() -> Option<View> {
        let ways = Ways::now()?;
        let here = ways.placed(crate::render::shadows::map::point_values(MESH_TRANSFORM.translation()));
        View::new(VIEW_TRANSFORM.matrix().values(), ways.pixel(), (!ways.flat() && here[2] < -1e-4).then(|| [here[0] / here[2], here[1] / here[2]]))
    }

    /// `matrix`: the world's axes in the camera's. `pixel`: what a game pixel right, one down and one of depth are in the
    /// camera's space, along its own axes. `aside`: with perspective, how far right and up of the camera's middle the object is, by its depth.
    fn new(matrix: [f32; 9], pixel: [f32; 3], aside: Option<[f32; 2]>) -> Option<View> {
        let perspective = aside.is_some();
        let [x, y] = aside.unwrap_or_default();
        // What moves a point there on the screen is its way across less what its depth takes from it.
        let row = |r: usize| std::array::from_fn(|i| matrix[3 * r + i] - [x, y, 0.0][r] * matrix[6 + i]);
        let right = unit(row(0))?;
        let toward = unit(cross(row(0), row(1)))?;
        let toward = if dot(toward, row(2)) < 0.0 { toward.map(|v| -v) } else { toward };
        let along = dot(row(1), right);
        let up = unit(std::array::from_fn(|i| row(1)[i] - along * right[i]))?;
        let axes = [right, up, toward];
        // The camera's coordinates of the viewer's axes, turned around by Cramer's rule.
        let [a, b, c]: [[f32; 3]; 3] = std::array::from_fn(|r| axes.map(|axis| dot(row(r), axis)));
        let columns = [cross(b, c), cross(c, a), cross(a, b)];
        let whole = dot(a, columns[0]);
        (whole.abs() > 1e-12).then(|| View { axes, steps: std::array::from_fn(|k| columns[k].map(|v| v / whole * pixel[k])), perspective })
    }

    /// What lies `way` (game pixels right and down, and depth) from a point at `depth` in the viewer's axes (model_light.metal, `step_seen`).
    fn step(&self, way: [f32; 3], depth: f32) -> [f32; 3] {
        let far = if self.perspective { depth } else { 1.0 };
        std::array::from_fn(|i| (self.steps[0][i] * way[0] + self.steps[1][i] * way[1]) * far + self.steps[2][i] * way[2])
    }

    /// A way of the world in the viewer's axes.
    fn seen(&self, way: [f32; 3]) -> [f32; 3] {
        self.axes.map(|axis| dot(axis, way))
    }
}

/// The shader's `Look`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Look {
    /// How much of the light at each pixel, of the materials and of the place's colour, and the object's number in
    /// the outlines.
    on: Vector4,
    /// Toward the light, and how far limbs darken each other.
    light: Vector4,
    /// The world's up, and 1 for a model whose normals come with its points, with twice `--model-light-debug`.
    up: Vector4,
    /// `View::steps`; their last ones 1 with perspective, the feet's depth and how high the body's middle is above them
    /// (`scenery_light::Light`).
    steps: [Vector4; 3],
    /// The place's colour, as bright as white; its last 1 for the monsters' wet flesh.
    place: Vector4,
    /// The strongest lights of attacks and fire on the body (`shines`): where, from its feet in the viewer's axes, and 1 / their reach;
    /// their colour with their strength, and a metre.
    shines: [Vector4; SHINES],
    shine_colours: [Vector4; SHINES],
}

/// Whether models need any of it.
pub fn on() -> bool {
    let s = crate::state();
    s.direct3d && (s.model_light || s.model_materials || s.place_colour)
}

/// The values for a lit draw: `smooth` for a smoothed model (with normals), `materials` where its skin has maps.
pub fn look(light: &crate::render::scenery_light::Light, number: u32, smooth: bool, materials: bool, wet: bool) -> Look {
    let s = crate::state();
    // The game's flat faces are right for a gun or a crate, not for a body that is not smoothed (--no-smooth-models:
    // then the shadows shade it, `ShadowParams::lit_apart`).
    if !on() || light.over_body || !smooth && !(light.is_thing && s.smooth_models) {
        return Look::default();
    }
    let Some(view) = View::now() else { return Look::default() };
    let share = |on: bool, strength: f32| if on { strength } else { 0.0 };
    let [x, y, z] = lit_from(&view);
    let [a, b, c] = unit(view.seen([0.0, 1.0, 0.0])).unwrap_or([0.0, 1.0, 0.0]);
    let [r, g, blue] = light.place;
    let [across, down, deep] = view.steps;
    let with = |[x, y, z]: [f32; 3], w: f32| [x, y, z, w];
    let (shines, shine_colours) = shines(light, &view);
    let steps = [with(across, view.perspective as u32 as f32), with(down, light.feet_depth), with(deep, light.middle)];
    Look {
        on: [share(s.model_light, s.model_light_strength), share(materials, s.model_materials_strength), share(s.place_colour && r + g + blue > 0.0, s.place_colour_strength), number as f32],
        light: [x, y, z, reach()],
        up: [a, b, c, (smooth as u32 + 2 * s.model_light_debug) as f32],
        steps,
        place: [r, g, blue, wet as u32 as f32],
        shines,
        shine_colours,
    }
}

/// How high above the `feet` (on screen, with their depth) the points of a draw are, in a person's heights: their sum and how
/// many. None without the light at each pixel.
pub fn heights(feet: [f32; 3], points: &[Vertex]) -> Option<[f32; 2]> {
    let s = crate::state();
    let view = View::now().filter(|_| s.direct3d && s.model_light)?;
    let up = unit(view.seen([0.0, 1.0, 0.0]))?;
    let person = PERSON / REACH * reach();
    let sum: f32 = points.iter().map(|v| dot(view.step([v.x - feet[0], v.y - feet[1], v.z - feet[2]], v.z), up) / person).filter(|h| h.is_finite()).sum();
    Some([sum, points.len() as f32])
}

/// How much depth one of the models' lengths is, straight away from the viewer, for the part being drawn; 0 where the camera isn't known.
pub fn length_deep() -> f32 {
    let Some(view) = View::now() else { return 0.0 };
    let deep = dot(view.steps[2], view.steps[2]).sqrt();
    if deep > 1e-9 { reach() / REACH / deep } else { 0.0 }
}

/// `REACH` in the world's lengths, for the part being drawn.
fn reach() -> f32 {
    let part = MESH_TRANSFORM.matrix().values();
    let across = [part[0], part[1], part[2]];
    REACH * dot(across, across).sqrt().max(1e-6)
}

/// The lights of attacks and fire a body takes over (`Look::shines`): the strongest at its middle. A body holds its own fire within it, which is on
/// no side of it, and a shocked one its current.
fn shines(light: &crate::render::scenery_light::Light, view: &View) -> ([Vector4; SHINES], [Vector4; SHINES]) {
    let (mut places, mut colours) = ([[0.0; 4]; SHINES], [[0.0; 4]; SHINES]);
    let lights = crate::render::effect_lights::shines();
    let Some(ways) = Ways::now().filter(|_| !lights.is_empty()) else { return (places, colours) };
    let feet = ways.at([light.feet[0], light.feet[1], light.feet_depth]);
    let mut on: Vec<(f32, Vector4, Vector4)> = lights.iter().filter(|l| l.of.is_none() || l.of != light.outline).filter_map(|l| {
        let way: [f32; 3] = std::array::from_fn(|i| l.at[i] - feet[i]);
        let aside = way[0].hypot(way[2]) / l.metre;
        let free = ((aside - WITHIN.0) / (WITHIN.1 - WITHIN.0)).clamp(0.0, 1.0);
        let far = aside.hypot(way[1] / l.metre - 1.0);
        let ends = (1.0 - (far * l.metre / l.reach).powi(2)).max(0.0);
        let strong = free * l.colour.iter().copied().fold(0.0, f32::max) * ends * ends / (0.6 + 0.4 * far * far);
        let [x, y, z] = view.seen(way);
        let [r, g, b] = l.colour.map(|c| c * free);
        (strong > 0.004 && [x, y, z].iter().all(|v| v.is_finite())).then_some((strong, [x, y, z, 1.0 / l.reach], [r, g, b, l.metre]))
    }).collect();
    on.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (i, (_, place, colour)) in on.into_iter().take(SHINES).enumerate() {
        (places[i], colours[i]) = (place, colour);
    }
    (places, colours)
}

/// The way to the light that shades the object being drawn, in the viewer's axes.
fn lit_from(view: &View) -> [f32; 3] {
    unit(shadows_light().map_or(LIGHT, |way| view.seen(way))).unwrap_or(LIGHT)
}

/// The same right and down on the screen, for the rim light's side (scenery_light.rs); none without the light at each pixel.
pub fn shaded_from() -> Option<[f32; 2]> {
    let s = crate::state();
    let view = View::now().filter(|_| s.direct3d && s.model_light)?;
    let [x, y, _] = lit_from(&view);
    Some([x, -y])
}

/// The way from the object being drawn to the light its shadow comes from, in the world.
fn shadows_light() -> Option<[f32; 3]> {
    let ways = Ways::now()?;
    match crate::render::shadows::map::last_light()? {
        Shadowing::Direction(way) => Some(ways.world_way(way)),
        Shadowing::Point(place) => {
            let light = ways.world(place);
            let here = crate::render::shadows::map::point_values(MESH_TRANSFORM.translation());
            Some(std::array::from_fn(|i| light[i] - here[i]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A walk's camera flattens the world: what it shows of a step right, up and toward the viewer still comes out whole.
    #[test]
    fn a_flattened_camera_gives_true_lengths() {
        // Seen from above at 45 degrees, its depths a hundredth and slanted.
        let (s, k) = (0.5f32.sqrt(), 0.01);
        let matrix = [2.0, 0.0, 0.0, 0.0, 2.0 * s, 2.0 * s, 0.0, 0.0, k];
        let view = View::new(matrix, [1.0, -1.0, -1.0], None).expect("a camera");
        for axis in [[1.0, 0.0, 0.0], [0.0, s, s], [0.0, -s, s]] {
            let camera: [f32; 3] = std::array::from_fn(|r| (0..3).map(|c| matrix[3 * r + c] * axis[c]).sum());
            let (right, down, depth) = (camera[0], -camera[1], -camera[2]);
            let back: [f32; 3] = std::array::from_fn(|i| view.steps[0][i] * right + view.steps[1][i] * down + view.steps[2][i] * depth);
            let seen = view.seen(axis);
            assert!((0..3).all(|i| (back[i] - seen[i]).abs() < 1e-3), "{axis:?}: {back:?} for {seen:?}");
        }
    }

    /// With perspective, toward the viewer is along the ray through the object, wherever on the screen that is.
    #[test]
    fn the_viewer_is_where_the_ray_comes_from() {
        let level = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        // Ten before the camera and ten right of its middle.
        let view = View::new(level, [1.0; 3], Some([-1.0, 0.0])).expect("a camera");
        let half = 0.5f32.sqrt();
        assert!((0..3).all(|i| (view.axes[2][i] - [-half, 0.0, half][i]).abs() < 1e-6), "{:?}", view.axes);
    }
}
