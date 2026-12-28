//! flame.rs: the flame over a burning character doesn't burn on the characters in front of it.
//!
//! **The original:** a burning character's status draw (`character_status_draw`, f_004dc700) lays
//! the "Flame" sprite over it: one upright quad as large as its screen rectangle, all of it at the
//! nearest depth of its model, so the flame covers the whole body. Where the body reaches past
//! another character (an arm, a claw), the quad stands in the middle of that character: what is
//! nearer than the claw's tip hides the flame and the rest burns, cut off along a hard line.
//! No other single depth is right: farther back, the burning body's own limbs stick out of the flame.
//!
//! **How:** the flame gets a soft depth, taken on the ground. Its draw is marked (`draw`), and at each of
//! its pixels the renderer looks up which body is nearest there, and how near, in the texture the
//! rim light uses (`Renderer::draw_outlines`, kept up for this also without a rim light):
//! - on the burning one: all of the flame;
//! - on another fighter or obstacle: from none to all, by how much of the burning body lies nearer
//!   the camera than the pixel's place on the ground (`Ground`), whatever the heights: the middle
//!   line of the burning body over the ground, and how far its parts lie from it (`Spread`, from the
//!   vertices of its draws). So one standing in front of it is clear though an arm reaches past,
//!   and one it has fallen past stands in the fire;
//! - elsewhere (scenery, animated scenery, items): by the quad's depth, as the original.
//!
//! A dying body fading out is drawn after the others, see-through, just before its flame. A burning
//! one is added to the texture then (`fading`), so its flame keeps to the rules above; another's
//! flame meets any fading body by the quad's depth, as in the original.
//!
//! Metal only, not in the original's look, and in battles only (the walk's camera has no true depth). `--no-flame-behind-characters` turns this off (the original).

use bridge::characters::Character;
use bridge::models::{PERSPECTIVE, PERSPECTIVE_SCALE, VIEW_TRANSFORM};
use bridge::renderer::{PROJECTION_HEIGHT, PROJECTION_WIDTH};
use bridge::world::WorldObject;
use std::cell::Cell;

use crate::render::renderer::Vertex;
use crate::render::shadows::map::SCREEN_DEPTH;

/// How far from its body's middle line the flame goes from none to all, in standard deviations of
/// the body's parts from it.
const SOFTNESS: f32 = 1.5;

thread_local! {
    /// The character whose status is drawn (`status`).
    static OWNER: Cell<Option<Character>> = const { Cell::new(None) };
    /// The burning character while its flame's quad is drawn (`draw`).
    static BURNING: Cell<Option<Character>> = const { Cell::new(None) };
}

/// Around a character's status draw: whose flame it may draw.
pub fn status<R>(this: Character, draw: impl FnOnce() -> R) -> R {
    OWNER.set(Some(this));
    let result = draw();
    OWNER.set(None);
    crate::render::fire::status_drawn(this);
    result
}

/// For the hook on `draw_sprite` at `FLAME_SPRITE`: the volumetric fire (fire.rs) or, where there is
/// none, the game's draw with the flame marked.
pub fn draw(original: impl FnOnce()) {
    if OWNER.get().is_some_and(crate::render::fire::draw) {
        return;
    }
    BURNING.set(OWNER.get().filter(|_| crate::state().flame_behind_characters && !crate::render::original_look::drawing()));
    original();
    BURNING.set(None);
}

/// Whether `object`, drawn see-through, is the burning body whose status is drawn: its flame follows.
pub fn fading(object: WorldObject) -> bool {
    crate::state().flame_behind_characters && !crate::render::original_look::drawing() && OWNER.get().is_some_and(|c| c.object() == object && c.burning().get() != 0)
}

/// Whether `who`'s status is being drawn: a body drawn in it fades out.
pub fn drawing_status(who: Character) -> bool {
    OWNER.get() == Some(who)
}

/// The character whose status is drawn: the bodies drawn then fade out, with the weapon in their hands.
pub fn owner() -> Option<Character> {
    OWNER.get()
}

/// Whether a character's status is drawn and not its flame: its marks and texts, which glow but
/// are no lights (lights.rs).
pub fn marking() -> bool {
    OWNER.get().is_some() && BURNING.get().is_none()
}

/// For the renderer, at every draw: the character whose flame it is.
pub fn burning() -> Option<Character> {
    BURNING.get()
}

/// The camera of a battle, as the flame needs it: a point on screen at a depth, taken to its place
/// on the ground, `across` the view and `along` it (away from the camera), whatever its height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    /// Each place is depth · (these · (x, y in game pixels, 1)).
    pub across: [f32; 3],
    pub along: [f32; 3],
}

impl Ground {
    /// The camera now; None with the walk's (orthographic, its world flattened: no true angles).
    pub fn now() -> Option<Ground> {
        if !PERSPECTIVE.get() {
            return None;
        }
        // The view's space has y up.
        let m = VIEW_TRANSFORM.matrix().values();
        Ground::new([m[1], m[4], m[7]], PERSPECTIVE_SCALE.get(), PROJECTION_WIDTH.get() as f32, PROJECTION_HEIGHT.get() as f32)
    }

    /// From the way up in camera space (y up, looking along -z) and the projection
    /// (`screen_to_camera`, render/shadows/map.rs).
    fn new(up: [f32; 3], k: f32, w: f32, h: f32) -> Option<Ground> {
        let length = up.iter().map(|v| v * v).sum::<f32>().sqrt();
        let up = up.map(|v| v / length);
        // The view's own way without its part up or down.
        let flat = [up[2] * up[0], up[2] * up[1], up[2] * up[2] - 1.0];
        let length = flat.iter().map(|v| v * v).sum::<f32>().sqrt();
        if !(length > 0.05) {
            return None;
        }
        let along = flat.map(|v| v / length);
        let across = [along[1] * up[2] - along[2] * up[1], along[2] * up[0] - along[0] * up[2], along[0] * up[1] - along[1] * up[0]];
        let k = k * SCREEN_DEPTH;
        let on_screen = |d: [f32; 3]| [-2.0 * d[0] / (w * k), 2.0 * d[1] / (h * k), (d[0] - d[1]) / k - d[2]].map(|v| v / SCREEN_DEPTH);
        Some(Ground { across: on_screen(across), along: on_screen(along) })
    }

    fn place(&self, v: &Vertex) -> [f32; 2] {
        [self.across, self.along].map(|a| v.z * (a[0] * v.x + a[1] * v.y + a[2]))
    }
}

/// Where the parts of a burning body lie on the ground, gathered from its draws of a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spread {
    count: f64,
    sum: [f64; 2],
    /// Across², across · along, along².
    products: [f64; 3],
}

impl Spread {
    pub fn add(&mut self, ground: &Ground, vertices: &[Vertex]) {
        for v in vertices {
            let [x, y] = ground.place(v).map(f64::from);
            self.count += 1.0;
            self.sum = [self.sum[0] + x, self.sum[1] + y];
            self.products = [self.products[0] + x * x, self.products[1] + x * y, self.products[2] + y * y];
        }
    }

    /// Its middle line over the ground (along = 0 + 1 · across) and how far its parts lie from it
    /// (their standard deviation).
    fn line(&self) -> Option<[f32; 3]> {
        if self.count < 3.0 {
            return None;
        }
        let [x, y] = self.sum.map(|v| v / self.count);
        let xx = self.products[0] / self.count - x * x;
        let xy = self.products[1] / self.count - x * y;
        let yy = self.products[2] / self.count - y * y;
        let slope = if xx > 1e-12 { xy / xx } else { 0.0 };
        let off = (yy - slope * xy).max(0.0).sqrt();
        Some([(y - slope * x) as f32, slope as f32, off as f32])
    }
}

/// Whether a body's draws are gathered (`Spread`): it burns, and its flame is ours.
pub fn burns(object: WorldObject) -> bool {
    crate::state().flame_behind_characters && object.as_character().is_some_and(|c| !object.is_actor() && c.burning().get() != 0)
}

/// A body of the frame, in the order of their numbers in the outlines.
pub struct Body {
    pub object: WorldObject,
    /// It fades out (`fading`).
    pub fading: bool,
    /// Of a burning one.
    pub spread: Spread,
}

/// What the renderer needs to draw a flame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flame {
    /// The bodies (by their place, the first 64, as bits) it covers by where they stand, and its own.
    pub sides: [u64; 2],
    pub across: [f32; 3],
    pub along: [f32; 3],
    /// Its body's middle line over the ground (offset, slope) and how far to either side of it the
    /// flame goes from none to all.
    pub line: [f32; 3],
}

/// The flame of `burning` among the frame's `bodies`; None (as the original) when its own body is
/// not among them.
pub fn flame(burning: Character, bodies: &[Body]) -> Option<Flame> {
    let own = bodies.iter().take(64).position(|b| b.object == burning.object())?;
    let ground = Ground::now()?;
    let [offset, slope, off] = bodies[own].spread.line()?;
    let others = bodies.iter().take(64).enumerate().filter(|&(i, b)| i != own && !b.fading && !b.object.is_actor() && b.object.as_character().is_some());
    let soft = others.fold(0, |bits, (i, _)| bits | 1 << i);
    Some(Flame { sides: [soft, 1 << own], across: ground.across, along: ground.along, line: [offset, slope, off * SOFTNESS] })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A camera looking 30 degrees down, and a point `across`, `along` the ground and `up` from it
    /// (the camera 100 above) as it draws it. The game's projection scale is negative.
    fn camera() -> Ground {
        let (sin, cos) = 30f32.to_radians().sin_cos();
        Ground::new([0.0, cos, sin], -2.0, 640.0, 480.0).unwrap()
    }
    fn drawn(across: f32, along: f32, up: f32) -> Vertex {
        let (sin, cos) = 30f32.to_radians().sin_cos();
        let (up, k) = (up - 100.0, 2.0 * SCREEN_DEPTH);
        let (y, depth) = (along * sin + up * cos, along * cos - up * sin);
        Vertex { x: (across * k / depth + 1.0) * 320.0, y: (1.0 - y * k / depth) * 240.0, z: depth * SCREEN_DEPTH, rhw: 1.0 / depth, diffuse: 0, specular: 0, u: 0.0, v: 0.0 }
    }

    #[test]
    fn a_place_on_the_ground_is_the_same_at_any_height() {
        for up in [0.0, 10.0, 25.0] {
            let [across, along] = camera().place(&drawn(7.0, 300.0, up));
            assert!((across - 7.0).abs() < 0.01 && (along - 300.0).abs() < 0.01, "{across} {along}");
        }
    }

    #[test]
    fn a_lying_bodys_line_runs_along_it() {
        let mut spread = Spread::default();
        let body: Vec<Vertex> = (0..20).map(|i| drawn(i as f32, 300.0 - 0.5 * i as f32, (i % 3) as f32)).collect();
        spread.add(&camera(), &body);
        let [offset, slope, off] = spread.line().unwrap();
        assert!((offset - 300.0).abs() < 0.05 && (slope + 0.5).abs() < 0.01 && off < 0.05, "{offset} {slope} {off}");
    }

    #[test]
    fn a_body_without_draws_has_no_line() {
        assert_eq!(Spread::default().line(), None);
    }
}
