//! scenery_light.rs: the characters and objects lit by the painted scenery around them (Direct3D
//! on Metal only). The original lights every body evenly, so a hero walking from a dark corner
//! into a bright one looked the same in both.
//!
//! **How** (`RUNTIME.md`, "Light from the scenery"): once per location the whole map the game
//! holds (its colours and its depth picture) is shrunk into cells of `CELL` game pixels: their
//! mean colour in linear light and mean Z, over the pixels with a depth. A lit draw's light is
//! gathered from the cells around where its object stands, nearer ones counting more, each as
//! much as its Z is near the ground's under the feet (so a bright wall far behind a character,
//! or a pillar in front of it, doesn't light it), and set against the running mean colour of the
//! cells in view (eased over `ADAPT_SECONDS`, as eyes adapt), softened by `scenery-light-strength`
//! and limited: the picture's overall look stays as it was, a character in a dark corner gets
//! darker, one by a lamp brighter and tinted. The renderer multiplies the draw's colours by it.
//! Every part of an object (body, the weapon in its hands) takes the light at its feet, so the
//! parts agree. All on the CPU: a few dozen cells a draw, no GPU pass.
//!
//! **What is lit:** on the location's screen, what `object_draw` draws for a character's body
//! (the dinghy and other actors too, and a dying one's fade-out), the weapon in its hands and an
//! item on the ground; not the effects' models (projectiles, beams, sparks, which glow), the
//! battle's tile marker (a square model) or the main menu's 3D; nor the inventory's hero, whose
//! parts are drawn without `object_draw` (`model_drawn` ends a lit model).
//!
//! **Where an object stands:** a character's feet as the shadows find them (`note_feet`, from
//! the shadow caster hook in render/shadows/penumbra.rs); an object with none (an item on the
//! ground, an actor casting no shadow) by its draw's lowest point on screen. Zoomed, the screen
//! no longer maps onto the map by the camera's position: each object keeps its last light.
//!
//! **Limits:** the map is the painted picture without its animated sprites (.ba, .aba: fire,
//! flickering lamps), so those add no light; and a painting mixes light with surface colour
//! (a white wall reads as lit, a dark floor as shadowed), which the softening and the limits keep
//! from going far.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use bridge::camera::CAMERA;
use bridge::characters::{BODY_DRAW, WEAPON_DRAW, body_owner};
use bridge::items::{ITEM_DRAW, ITEM_PULSE_DRAW};
use bridge::location::DRAWING_OBJECT;
use bridge::models::{MeshFaces, is_mesh_index_list, is_mesh_part_draw};
use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};
use bridge::world::WorldObject;
use bridge::caller;

use crate::render::renderer::Vertex;

/// Game pixels a side of a cell the map is shrunk into.
const CELL: usize = 8;
/// How fast the running mean follows a change in view, in seconds (to about two thirds of it).
const ADAPT_SECONDS: f32 = 3.0;
/// The share of the scenery's colour kept in the tint (0 brightness only), and the tint's and
/// the brightness factor's limits.
const COLOUR: f32 = 0.5;
const TINT: (f32, f32) = (0.75, 1.3);
const BRIGHTNESS: (f32, f32) = (0.45, 1.6);
/// The cells gathered around the feet: across, and up (negative) and down from them.
const ACROSS: i32 = 4;
const ROWS: (i32, i32) = (-5, 2);
/// How far the cells' weight reaches, in cells (a Gaussian's sigma), around a point a cell above
/// the feet (the ground the object stands on and the scenery just behind it).
const REACH: f32 = 2.5;

/// The map shrunk into cells: per cell the mean linear colour times `a`, `a` the share of its
/// pixels with a depth, and their mean Z (0..1) times `a`.
struct Cells {
    key: u64,
    width: usize,
    height: usize,
    cells: Vec<[f32; 5]>,
}

#[derive(Default)]
struct State {
    cells: Option<Cells>,
    /// The log of the running mean colour of the cells in view.
    mean: Option<[f32; 3]>,
    /// When the mean last moved (`Clock::now`).
    moved: Option<Duration>,
    /// A location was loaded: the mean starts over.
    reset: bool,
    /// Each object's last light, for zoomed frames.
    last: HashMap<WorldObject, [f32; 3]>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State { reset: true, ..State::default() });
    /// The model `object_draw` draws now is lit (a body, a weapon in hand, an item).
    static LIT_MODEL: Cell<bool> = const { Cell::new(false) };
    /// Its object: a character's own body its character, else the location's object drawing
    /// (the weapon in a character's hands: the character).
    static OBJECT: Cell<Option<WorldObject>> = const { Cell::new(None) };
    /// The last mesh faces call came from a lit model's part (`object_draw`'s parts).
    static PART: Cell<bool> = const { Cell::new(false) };
    /// Each shadow caster's feet on screen (game pixels), as last found.
    static FEET: RefCell<HashMap<WorldObject, [f32; 2]>> = RefCell::new(HashMap::new());
}

/// A location was loaded (depth_calibration.rs).
pub fn new_location() {
    STATE.with_borrow_mut(|s| {
        s.reset = true;
        s.last.clear();
    });
    FEET.with_borrow_mut(|f| f.clear());
}

/// From the hook on `object_draw`, before it draws: whether the model that follows is lit, and
/// whose it is.
pub fn note_model() {
    if crate::state().scenery_light {
        let from = caller();
        LIT_MODEL.set(CURRENT_SCREEN.get() == SCREEN_LOCATION && [BODY_DRAW, WEAPON_DRAW, ITEM_DRAW, ITEM_PULSE_DRAW].contains(&from));
        OBJECT.set(if from == BODY_DRAW { body_owner().map(|c| c.object()) } else { DRAWING_OBJECT.get() });
    }
}

/// After `object_draw`: what draws its meshes outside it (the inventory's hero, its parts drawn
/// without `object_draw`) is not lit.
pub fn model_drawn() {
    LIT_MODEL.set(false);
}

/// From the hook on the mesh faces routines (hooks.rs), before the original runs: whether the
/// draw that follows is a lit model's part (only `mesh_part_draw` draws an object's parts; the
/// enemy attack effects and the facing arrows call the same routines for their own meshes).
pub fn note_part(_faces: Option<MeshFaces>, _count: i32) {
    PART.set(crate::state().scenery_light && LIT_MODEL.get() && is_mesh_part_draw(caller()));
}

/// A shadow caster's feet on screen (render/shadows/penumbra.rs).
pub fn note_feet(object: Option<WorldObject>, x: f32, y: f32) {
    if let Some(o) = object.filter(|_| crate::state().scenery_light) {
        FEET.with_borrow_mut(|f| {
            if f.len() < 256 || f.contains_key(&o) {
                f.insert(o, [x, y]);
            }
        });
    }
}

/// The scenery's light on this Direct3D draw (`vertices` in game pixels), if it is lit: a factor
/// on its colours (in the game's colours' terms, not linear) and whether to show it alone
/// (`--scenery-light-debug`). Lit: a triangle list from the game's mesh index list after a lit
/// model's part was noted, not in F1's original look (whose 3D the original lit evenly).
pub fn light(kind: u32, index_at: u32, vertices: &[Vertex]) -> Option<([f32; 3], bool)> {
    let s = crate::state();
    if !s.scenery_light || !PART.get() || kind != 4 || !is_mesh_index_list(index_at) {
        return None;
    }
    if crate::game::motion::facing_arrows::drawing() || crate::render::original_look::drawing() {
        return None;
    }
    let (strength, sigma, debug) = (s.scenery_light_strength, s.scenery_light_depth, s.scenery_light_debug);
    let now = s.clock.now();
    let object = OBJECT.get();
    let camera = CAMERA;
    let zoomed = camera.drawing_zoomed().get();
    let at = object.and_then(|o| FEET.with_borrow(|f| f.get(&o).copied())).or_else(|| {
        vertices.iter().max_by(|a, b| a.y.total_cmp(&b.y)).map(|v| [v.x, v.y])
    });
    let light = STATE.with_borrow_mut(|st| {
        if zoomed {
            return object.and_then(|o| st.last.get(&o).copied());
        }
        st.update(now);
        let mean = st.mean?.map(f32::exp);
        let at = at?;
        let place = [camera.x().get() as f32 + at[0], camera.y().get() as f32 + at[1]];
        let (local, share) = st.cells.as_ref()?.gather(place, sigma, mean);
        let light = if debug == 2 { [share; 3] } else { factor(local, mean, strength) };
        if let Some(o) = object {
            if st.last.len() < 256 || st.last.contains_key(&o) {
                st.last.insert(o, light);
            }
        }
        Some(light)
    })?;
    Some((light, debug != 0))
}

impl State {
    /// The cells for the location's map (made anew when the map changed) and the running mean
    /// eased toward the cells in view, at most once per moment of the clock.
    fn update(&mut self, now: Duration) {
        if self.moved == Some(now) && self.cells.is_some() {
            return;
        }
        let Some((key, w, h, pictures)) = crate::render::background_plane::map_for_light(self.cells.as_ref().map(|c| c.key)) else { return };
        if let Some((colours, depths)) = pictures {
            self.cells = Some(Cells::new(key, w, h, &colours, &depths));
            self.reset = true;
        }
        let Some(cells) = &self.cells else { return };
        let camera = CAMERA;
        let at = [camera.x().get(), camera.y().get()];
        let clip = [camera.clip_left().get(), camera.clip_top().get(), camera.clip_right().get() + 1, camera.clip_bottom().get() + 1];
        let Some(view) = cells.mean([at[0] + clip[0], at[1] + clip[1], at[0] + clip[2], at[1] + clip[3]]) else { return };
        let view = view.map(|v| v.max(1e-4).ln());
        let rate = match (self.moved, self.mean) {
            (Some(t), Some(_)) if !self.reset => 1.0 - (-now.saturating_sub(t).as_secs_f32() / ADAPT_SECONDS).exp(),
            _ => 1.0,
        };
        let old = self.mean.unwrap_or(view);
        self.mean = Some(std::array::from_fn(|i| old[i] + (view[i] - old[i]) * rate));
        self.moved = Some(now);
        self.reset = false;
    }
}

impl Cells {
    /// The map (`w` × `h` game pixels: its 565 colours and its Z-buffer depths) shrunk into cells.
    fn new(key: u64, w: usize, h: usize, colours: &[u16], depths: &[u16]) -> Cells {
        let linear: Vec<f32> = (0..256).map(|v| (v as f32 / 255.0).powf(2.2)).collect();
        let (width, height) = (w.div_ceil(CELL), h.div_ceil(CELL));
        let mut cells = vec![[0.0f32; 5]; width * height];
        for y in 0..h {
            let row = &mut cells[(y / CELL) * width..][..width];
            for x in 0..w {
                let d = depths[y * w + x];
                if d == u16::MAX {
                    continue;
                }
                let [r, g, b] = rgb565(colours[y * w + x]);
                let c = &mut row[x / CELL];
                c[0] += linear[r as usize];
                c[1] += linear[g as usize];
                c[2] += linear[b as usize];
                c[3] += 1.0;
                c[4] += d as f32 / 65535.0;
            }
        }
        // Sums into means times the share of pixels with a depth (edge cells hold fewer pixels).
        for (i, c) in cells.iter_mut().enumerate() {
            let (cx, cy) = (i % width, i / width);
            let pixels = ((w - cx * CELL).min(CELL) * (h - cy * CELL).min(CELL)) as f32;
            *c = c.map(|v| v / pixels);
        }
        Cells { key, width, height, cells }
    }

    /// The cells' values at `p` (in cells), between the four nearest (clamped at the edges).
    fn sample(&self, p: [f32; 2]) -> [f32; 5] {
        let x = (p[0] - 0.5).clamp(0.0, (self.width - 1) as f32);
        let y = (p[1] - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at = |x: usize, y: usize| self.cells[y * self.width + x];
        let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
        std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
    }

    /// The mean linear colour of the cells within `rect` (map pixels, the end exclusive),
    /// weighted by their share of pixels with a depth.
    fn mean(&self, rect: [i32; 4]) -> Option<[f32; 3]> {
        let cell = |v: i32, last: usize| (v.max(0) as usize / CELL).min(last);
        let (x0, x1) = (cell(rect[0], self.width - 1), cell(rect[2] - 1, self.width - 1));
        let (y0, y1) = (cell(rect[1], self.height - 1), cell(rect[3] - 1, self.height - 1));
        let mut sum = [0.0f32; 4];
        for y in y0..=y1 {
            for c in &self.cells[y * self.width + x0..=y * self.width + x1] {
                for i in 0..4 {
                    sum[i] += c[i];
                }
            }
        }
        (sum[3] > 0.0).then(|| [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3]])
    }

    /// The light where an object stands at map pixel `feet`: the cells around it, nearer ones
    /// counting more, each as much as its Z is within `sigma` of the ground's under the feet;
    /// where little scenery is near in depth, `mean` makes up the rest. Also the share of the
    /// weight the scenery gave (for `--scenery-light-debug 2`).
    fn gather(&self, feet: [f32; 2], sigma: f32, mean: [f32; 3]) -> ([f32; 3], f32) {
        let at = [feet[0] / CELL as f32, feet[1] / CELL as f32];
        let under = self.sample(at);
        let ground = (under[3] > 0.001).then(|| under[4] / under[3]);
        let (mut sum, mut weight, mut near_all) = ([0.0f32; 3], 0.0f32, 0.0f32);
        for j in ROWS.0..=ROWS.1 {
            for i in -ACROSS..=ACROSS {
                let near = (-0.5 * ((i * i + (j + 1) * (j + 1)) as f32) / (REACH * REACH)).exp();
                near_all += near;
                let c = self.sample([at[0] + i as f32, at[1] + j as f32]);
                if c[3] <= 0.001 {
                    continue;
                }
                let gate = ground.map_or(0.0, |g| (c[4] / c[3] - g) / sigma);
                let w = near * (-gate * gate).exp();
                for k in 0..3 {
                    sum[k] += w * c[k];
                }
                weight += w * c[3];
            }
        }
        let prior = 0.1 * near_all;
        (std::array::from_fn(|k| (sum[k] + prior * mean[k]) / (weight + prior)), weight / (weight + prior))
    }
}

fn rgb565(p: u16) -> [u8; 3] {
    let (r, g, b) = ((p >> 11) & 31, (p >> 5) & 63, p & 31);
    [((r << 3) | (r >> 2)) as u8, ((g << 2) | (g >> 4)) as u8, ((b << 3) | (b >> 2)) as u8]
}

fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// The factor on the game's colours for the light `local` against the mean `mean` (both linear):
/// the brightness ratio to the power `strength`, limited, times the local colour's tint against
/// the mean's, kept by `COLOUR` share and limited; in the game's colours' terms (gamma 2.2).
fn factor(local: [f32; 3], mean: [f32; 3], strength: f32) -> [f32; 3] {
    let (lr, lm) = (luminance(local).max(1e-4), luminance(mean).max(1e-4));
    let f = (lr / lm).powf(strength).clamp(BRIGHTNESS.0, BRIGHTNESS.1);
    let tint: [f32; 3] = std::array::from_fn(|k| 1.0 + ((local[k] / lr) / (mean[k] / lm).max(1e-3) - 1.0) * COLOUR);
    let l = luminance(tint).max(1e-4);
    std::array::from_fn(|k| (f * (tint[k] / l).clamp(TINT.0, TINT.1)).powf(1.0 / 2.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_as_the_mean_changes_nothing() {
        let f = factor([0.2, 0.1, 0.05], [0.2, 0.1, 0.05], 0.5);
        assert!(f.iter().all(|v| (v - 1.0).abs() < 1e-5), "{f:?}");
    }

    #[test]
    fn darker_and_brighter_places_stay_within_the_limits() {
        let mean = [0.1; 3];
        let (low, high) = (BRIGHTNESS.0.powf(1.0 / 2.2), BRIGHTNESS.1.powf(1.0 / 2.2));
        assert!((factor([0.001; 3], mean, 0.5)[0] - low).abs() < 1e-5);
        assert!((factor([10.0; 3], mean, 0.5)[0] - high).abs() < 1e-5);
        // Twice the mean's light, softened by the square root.
        assert!((factor([0.2; 3], mean, 0.5)[0] - 2f32.sqrt().powf(1.0 / 2.2)).abs() < 1e-5);
    }

    #[test]
    fn scenery_far_behind_the_feet_gives_no_light() {
        // A 32 × 32 map: dark ground at Z 0.5 below a bright wall at Z 0.9 (the top 8 rows).
        let (w, h) = (32, 32);
        let colours: Vec<u16> = (0..w * h).map(|i| if i / w < 8 { 0xffff } else { 0x2104 }).collect();
        let depths: Vec<u16> = (0..w * h).map(|i| if i / w < 8 { (0.9 * 65535.0) as u16 } else { (0.5 * 65535.0) as u16 }).collect();
        let cells = Cells::new(1, w, h, &colours, &depths);
        let mean = [0.05; 3];
        let (gated, _) = cells.gather([16.0, 28.0], 0.05, mean);
        let (open, _) = cells.gather([16.0, 28.0], 100.0, mean);
        assert!(luminance(gated) < luminance(open) * 0.5, "{gated:?} {open:?}");
    }
}
