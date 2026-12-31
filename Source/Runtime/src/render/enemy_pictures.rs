//! The battle summary's defeated enemies drawn from their 3D models (Direct3D on Metal;
//! `--no-detailed-enemy-pictures` for the game's own pictures). The summary shows a hero's kills
//! as small pictures (`icons\`, 92×85), renders of the models from the game's making. The window
//! draws every sprite again at its own resolution (portraits.rs, pictures.rs); for these it takes
//! a picture of the model as the battle shows it: smoothed, with its upscaled textures.
//!
//! **When:** the summary knows only the kinds a hero defeated, and the enemies are gone by then.
//! So a kind's picture is made during the battle, the first time one of the kind stands idle
//! on screen (`before_draw`, one kind a frame).
//!
//! **How:** the game draws the character once more (`character_draw`), with the camera and the
//! character's angle set for the picture (`pose`) and put back after. The draws it sends are recorded
//! (`record`, from ddraw.rs), not drawn, and nothing else learns of them. Then the renderer draws
//! them into a picture of their own (renderer/apart.rs), fitted by the shape they cover (`fit`); all but
//! the largest enemies fill less of it (`share`). The
//! picture is read back when the summary first shows it.
//!
//! **The light:** the game's own on the model, which stands still in the world: every enemy faces
//! the same way, so it falls on each from the same side. Along the outline's right
//! side runs a strong red light, to look menacing beside the heroes' green-lit portraits.

use bridge::battle::{BATTLE_RUNNING, BATTLE_SUMMARY, Unit};
use bridge::camera::{CAMERA, VIEW_3D, VIEW_SCALES, ZOOM, camera_build_projection};
use bridge::characters::{CHARACTER_SCALE, Character, character_draw};
use bridge::models::{PERSPECTIVE, SHADOW_PASS, WORLD_TRANSFORM};
use bridge::renderer::{PROJECTION_FAR, PROJECTION_HEIGHT, PROJECTION_NEAR, PROJECTION_WIDTH};
use bridge::sprites::SpriteSet;
use bridge::Var;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::cell::{Cell, RefCell};

use crate::platform::mac::cursor::Frame;
use crate::render::pictures::{Detail, Look};
use crate::render::renderer::{Apart, ApartDraw, ApartLight, TextureSource, Vertex};

/// The game's pictures' size, and how many pixels a side ours has for each of theirs: enough for
/// a screen of 3840 lines; the window averages them down to its own.
const PICTURE: (usize, usize) = (92, 85);
const SCALE: usize = 8;
/// The room left beside and below the figure in the picture, and above it, where the enemy's name
/// stands, in the game's pixels.
const MARGIN: f32 = 1.0;
const ABOVE_IT: f32 = 5.0;

/// An enemy at least this large (its height or width, whichever is more, in the world's units over
/// the location's `CHARACTER_SCALE`; a man is about 670) fills the picture. A smaller one is drawn
/// smaller, by the square root of how much smaller it is: in true proportion a man would fill two
/// thirds of it and the smallest, a seventh of this, would show no detail.
const FILLS: f32 = 1000.0;
const SMALLER: f32 = 0.5;

/// Whether a sprite set's `frames` are one of the game's own pictures, which only the summary shows.
pub fn is_games(frames: &[Arc<Frame>]) -> bool {
    matches!(frames, [f] if (f.width, f.height) == PICTURE)
}

/// Where the camera stands for a picture, in the view's units.
#[derive(Clone, Copy)]
struct Shot {
    /// What it looks at, from the figure's feet: to the picture's right and up.
    middle: [f32; 2],
    distance: f32,
    /// How large what it must see is.
    size: f32,
    /// Its width of view, in degrees.
    angle: f32,
}

/// The shot that only measures a figure (`measure`): from far enough for the largest in any
/// location (a location sets how large its figures are, from about 0.5 units a man to over 2).
const FAR: Shot = Shot { middle: [0.0, 0.0], distance: 30.0, size: 12.0, angle: 60.0 };
/// The picture's: how many times its size away from the figure, and its width of view, which the
/// figure doesn't fill (it is fitted to the picture afterwards).
const AWAY: f32 = 5.0;
const VIEW_ANGLE: f32 = 50.0;
/// How far above what it looks at the camera stands, for each unit of its distance.
const RAISED: f32 = 0.2;
/// How far the figure is turned from the camera, to the picture's left (radians).
const TURNED: f32 = 0.6;

/// The light: a factor on the game's, and the outline's (linear, from the right and a little above).
const LIGHT: ApartLight = ApartLight { body: 1.0, rim: [2.6, 0.10, 0.06], from: [0.9, -0.43], reach: 0.045 };

/// How many times a kind is seen before its picture is made (its textures are upscaled by then).
const SEEN: u32 = 10;

/// A kind's picture: being drawn, then its look for the window.
enum Picture {
    Drawn(Apart),
    Ready(Option<Arc<Look>>),
}

#[derive(Default)]
struct State {
    /// The battle these are of still runs.
    running: bool,
    pictures: HashMap<u32, Picture>,
    seen: HashMap<u32, u32>,
    /// The frame a picture was last made in: one a frame.
    made: Option<u32>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static RECORDING: Cell<bool> = const { Cell::new(false) };
    static RECORDED: RefCell<Vec<ApartDraw>> = const { RefCell::new(Vec::new()) };
}

/// On: the interface drawn by the window from the port's look, not `--no-detailed-enemy-pictures`.
fn enabled() -> bool {
    let s = crate::state();
    s.detailed_enemy_pictures && s.direct3d && !crate::render::original_look::live() && !crate::render::original_look::drawing()
}

/// While the game draws a character for its picture: its draws go to `record`, and no shadow, light or
/// blending between ticks takes them for the frame's.
pub fn recording() -> bool {
    RECORDING.get()
}

/// A draw of the character being recorded, as the renderer would get it.
pub fn record(vertices: Vec<Vertex>, indices: Vec<u16>, states: &BTreeMap<u32, u32>, texture: Option<TextureSource>) {
    if !indices.is_empty() && indices.iter().all(|&i| (i as usize) < vertices.len()) {
        RECORDED.with_borrow_mut(|r| r.push(ApartDraw { vertices, indices, states: states.clone(), texture }));
    }
}

/// From the hook on `character_draw`, before the frame's own drawing of `this`: its kind's picture
/// is made if it is an enemy standing idle in a battle and the kind has none yet.
pub fn before_draw(this: Character) {
    if BATTLE_RUNNING.get() == 0 {
        STATE.with_borrow_mut(|s| s.running = false);
        return;
    }
    let object = this.object();
    if !enabled() || recording() || SHADOW_PASS.get() != 0 || !PERSPECTIVE.get() || object.is_hero_class() {
        return;
    }
    let Some(kind) = Unit::of(object).map(|u| u.id().get()) else { return };
    let frame = crate::state().ddraw.frames;
    let wanted = STATE.with_borrow_mut(|s| {
        if !s.running {
            *s = State { running: true, ..State::default() };
        }
        if s.pictures.contains_key(&kind) || s.made == Some(frame) || !idle(this) {
            return false;
        }
        let seen = s.seen.entry(kind).or_default();
        *seen += 1;
        *seen >= SEEN
    });
    if !wanted {
        return;
    }
    let started = std::time::Instant::now();
    let Some(drawn) = make(this) else {
        // Not tried again: the summary shows the game's picture.
        STATE.with_borrow_mut(|s| s.pictures.insert(kind, Picture::Ready(None)));
        eprintln!("gorky17: warning: no picture of enemy kind {kind}");
        return;
    };
    if crate::state().log_bridge || crate::state().dump_enemy_pictures.is_some() {
        eprintln!("gorky17: enemy picture: kind {kind} drawn in {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
    }
    if let Some(folder) = &crate::state().dump_enemy_pictures {
        dump(folder, kind, &drawn);
    }
    STATE.with_borrow_mut(|s| {
        s.made = Some(frame);
        s.pictures.insert(kind, Picture::Drawn(drawn));
    });
}

/// Whether `this` stands with nothing to do and looks as it always does (the Invisible, unseen
/// while idle, counts).
fn idle(this: Character) -> bool {
    this.stands() && this.away().get() == 0 && this.fading().get() == 0 && this.draw_state().get() == 0 && this.ice().get() < 1
}

/// Values of the game set for a while.
#[derive(Default)]
struct Kept {
    floats: Vec<(Var<f32>, f32)>,
    ints: Vec<(Var<i32>, i32)>,
}

impl Kept {
    fn float(&mut self, at: Var<f32>, value: f32) {
        self.floats.push((at, at.get()));
        at.set(value);
    }
    fn int(&mut self, at: Var<i32>, value: i32) {
        self.ints.push((at, at.get()));
        at.set(value);
    }
    fn put_back(self) {
        self.floats.into_iter().rev().for_each(|(at, value)| at.set(value));
        self.ints.into_iter().rev().for_each(|(at, value)| at.set(value));
    }
}

/// `this` drawn into a picture.
fn make(this: Character) -> Option<Apart> {
    let (low, high) = bounds(corners(&shoot(this, FAR)?))?;
    let shot = closer(low, high, [PROJECTION_WIDTH.get() as f32, PROJECTION_HEIGHT.get() as f32]);
    let draws = shoot(this, shot)?;
    let size = (PICTURE.0 * SCALE, PICTURE.1 * SCALE);
    let place = fit(corners(&draws), size, share(shot.size, WORLD_TRANSFORM.matrix().values(), CHARACTER_SCALE.get()))?;
    crate::state().ddraw.metal.as_mut()?.draw_apart(draws, size, place, &LIGHT)
}

/// How much of the picture a figure `size` large in the view fills (1: all of it), by its true size:
/// the view's is that times the world transform's own scale (`m`; a location has one of two) and the
/// location's scale of its characters.
fn share(size: f32, m: [f32; 9], characters: f32) -> f32 {
    let true_size = size / (m[0].hypot(m[3]).hypot(m[6]) * characters);
    if true_size.is_finite() { (true_size / FILLS).powf(SMALLER).min(1.0) } else { 1.0 }
}

/// The corners of the triangles `draws` draw.
fn corners(draws: &[ApartDraw]) -> impl Iterator<Item = Vertex> {
    draws.iter().flat_map(|d| d.indices.iter().map(|&i| d.vertices[i as usize]))
}

/// The picture's shot of a figure `FAR` drew between `low` and `high`, in a frame of `frame` pixels.
fn closer(low: [f32; 3], high: [f32; 3], frame: [f32; 2]) -> Shot {
    let unit = 2.0 * (FAR.angle.to_radians() / 2.0).tan() * FAR.distance / frame[0];
    let middle = [((low[0] + high[0]) / 2.0 - frame[0] / 2.0) * unit, (frame[1] / 2.0 - (low[1] + high[1]) / 2.0) * unit];
    let size = (high[0] - low[0]).max(high[1] - low[1]) * unit;
    Shot { middle, distance: AWAY * size, size, angle: VIEW_ANGLE }
}

/// The draws of `this`, turned for its picture, as the camera sees it in `shot`.
fn shoot(this: Character, shot: Shot) -> Option<Vec<ApartDraw>> {
    let kept = pose(this, shot)?;
    camera_build_projection();
    RECORDED.with_borrow_mut(Vec::clear);
    RECORDING.set(true);
    character_draw::original(this);
    RECORDING.set(false);
    kept.put_back();
    camera_build_projection();
    Some(RECORDED.take())
}

/// Sets the camera for `shot` and turns `this`: what was there before, to put back.
fn pose(this: Character, shot: Shot) -> Option<Kept> {
    let [x, y, z, angle] = this.placement()?;
    let place = [x.get(), y.get(), z.get()];
    let (m, t) = (WORLD_TRANSFORM.matrix().values(), WORLD_TRANSFORM.translation());
    let t = [t.x().get(), t.y().get(), t.z().get()];
    // Where it stands in the view's space, y up; the camera stays on the battle's side of it.
    let at: [f32; 3] = std::array::from_fn(|r| (0..3).map(|c| m[3 * r + c] * place[c]).sum::<f32>() + t[r]);
    let (eye, target) = (VIEW_3D.eye(), VIEW_3D.target());
    let (dx, dz) = (eye.z().get() - target.z().get(), eye.x().get() - target.x().get());
    let length = dx.hypot(dz);
    if !length.is_finite() || length < 1e-3 {
        return None;
    }
    let (dx, dz) = (dx / length, dz / length);
    let facing = facing([[m[0], m[1]], [m[6], m[7]]], [dx, dz], TURNED)?;

    let mut kept = Kept::default();
    kept.float(angle, facing);
    kept.int(this.opacity(), 255);
    // The picture's right is up × toward the camera. The view's points are stored z, y, x.
    let [right, up] = shot.middle;
    let looks_at = [at[0] + dz * right, at[1] + up, at[2] - dx * right];
    let from = [looks_at[0] + dx * shot.distance, looks_at[1] + RAISED * shot.distance, looks_at[2] + dz * shot.distance];
    for (point, v) in [(target, looks_at), (eye, from)] {
        for (to, value) in point.coordinates().into_iter().zip([v[2], v[1], v[0]]) {
            kept.float(to, value);
        }
    }
    kept.float(VIEW_3D.roll(), 0.0);
    kept.float(VIEW_3D.aspect(), 1.0);
    kept.float(VIEW_3D.field_of_view(), shot.angle);
    // The whole frame shows the whole map, its middle straight ahead.
    kept.float(VIEW_SCALES.scale(1), 1.0);
    kept.float(ZOOM, 1.0);
    // The nearest and farthest the camera sees, as 1 less how far from the eye: each battle has
    // its own, some with nothing nearer than its ground.
    kept.float(PROJECTION_NEAR, 1.0 - (shot.distance - 2.0 * shot.size));
    kept.float(PROJECTION_FAR, 1.0 - (shot.distance + 2.0 * shot.size));
    kept.int(CAMERA.x(), 0);
    kept.int(CAMERA.y(), 0);
    kept.int(CAMERA.map_width(), PROJECTION_WIDTH.get());
    kept.int(CAMERA.map_height(), PROJECTION_HEIGHT.get());
    Some(kept)
}

/// The angle that turns a character toward `camera` (a direction in the view's ground plane, x and
/// z), but `turned` radians to the picture's left. `m`: the world's x and y axes there, by rows.
fn facing(m: [[f32; 2]; 2], camera: [f32; 2], turned: f32) -> Option<f32> {
    let (sin, cos) = turned.sin_cos();
    let way = [camera[0] * cos - camera[1] * sin, camera[1] * cos + camera[0] * sin];
    let determinant = m[0][0] * m[1][1] - m[0][1] * m[1][0];
    if determinant.abs() < 1e-12 {
        return None;
    }
    let x = (way[0] * m[1][1] - m[0][1] * way[1]) / determinant;
    let y = (m[0][0] * way[1] - way[0] * m[1][0]) / determinant;
    Some(y.atan2(x))
}

/// The least and most x, y and z of `vertices`; None without any extent.
fn bounds(vertices: impl Iterator<Item = Vertex>) -> Option<([f32; 3], [f32; 3])> {
    let (low, high) = vertices.fold(([f32::MAX; 3], [f32::MIN; 3]), |(low, high), v| {
        let p = [v.x, v.y, v.z];
        (std::array::from_fn(|i| low[i].min(p[i])), std::array::from_fn(|i| high[i].max(p[i])))
    });
    ((0..3).all(|i| (high[i] - low[i]).is_finite()) && low[0] < high[0] && low[1] < high[1]).then_some((low, high))
}

/// How the drawn `vertices` go into a picture of `size` pixels (`Renderer::draw_apart`'s `place`): `share`
/// times as large as fits, in the middle of the room below the name, the depths over most of 0 to 1.
fn fit(vertices: impl Iterator<Item = Vertex>, size: (usize, usize), share: f32) -> Option<([f32; 3], [f32; 3])> {
    let (low, high) = bounds(vertices)?;
    let extent: [f32; 3] = std::array::from_fn(|i| high[i] - low[i]);
    let (w, h, margin, top) = (size.0 as f32, size.1 as f32, MARGIN * SCALE as f32, ABOVE_IT * SCALE as f32);
    let scale = share * ((w - 2.0 * margin) / extent[0]).min((h - margin - top) / extent[1]);
    let deep = 0.9 / extent[2].max(1e-9);
    Some(([scale, scale, deep], [w / 2.0 - (low[0] + high[0]) / 2.0 * scale, (top + h - margin) / 2.0 - (low[1] + high[1]) / 2.0 * scale, 0.05 - low[2] * deep]))
}

/// `set`'s `frame` (decoded `f`) as the look of a defeated enemy's picture, while the summary is
/// up and its kind's was made. None for any other sprite.
pub fn look(set: SpriteSet, frame: u32, f: &Arc<Frame>) -> Option<Arc<Look>> {
    if frame != 0 || (f.width, f.height) != PICTURE || !BATTLE_SUMMARY.is_open() || !enabled() {
        return None;
    }
    STATE.with_borrow_mut(|s| {
        let kind = BATTLE_SUMMARY.kinds_shown_by(set).find(|k| s.pictures.contains_key(k))?;
        let picture = s.pictures.get_mut(&kind)?;
        if let Picture::Drawn(drawn) = picture {
            let detail = detail(&drawn.pixels(), (PICTURE.0 * SCALE, PICTURE.1 * SCALE));
            *picture = Picture::Ready(Some(Arc::new(Look::new(f.clone(), false, None, Some(detail)))));
        }
        match picture {
            Picture::Ready(look) => look.clone(),
            Picture::Drawn(_) => None,
        }
    })
}

/// A drawn picture's pixels (`Apart::pixels`) as a look's finer picture.
fn detail(pixels: &[[u8; 4]], (width, height): (usize, usize)) -> Detail {
    let (mut colour, mut shape) = (Vec::with_capacity(pixels.len() * 4), Vec::with_capacity(pixels.len() * 4));
    let mut narrow = Vec::with_capacity(pixels.len());
    for &[b, g, r, background] in pixels {
        let a = 255 - background;
        let own = |c: u8| if a == 0 { 0 } else { (c as u32 * 255 / a as u32).min(255) as u8 };
        let [b, g, r] = [own(b), own(g), own(r)];
        colour.extend_from_slice(&[b, g, r, 255]);
        shape.extend_from_slice(&[a, a, a, 255]);
        narrow.push((a > 0).then_some((r as u16 >> 3) << 11 | (g as u16 >> 2) << 5 | b as u16 >> 3));
    }
    Detail { frame: Arc::new(Frame { width, height, pixels: narrow }), alpha: None, reduces: true, ready: Some((colour, shape)) }
}

/// `--dump-enemy-pictures FOLDER`: a kind's picture as `<kind>.bmp`, on the summary's dark grey.
fn dump(folder: &std::path::Path, kind: u32, drawn: &Apart) {
    let over = |[b, g, r, background]: [u8; 4]| {
        let on_grey = |c: u8| (c as u32 + 40 * background as u32 / 255).min(255) as u8;
        [on_grey(b), on_grey(g), on_grey(r), 255]
    };
    let pixels: Vec<u8> = drawn.pixels().into_iter().flat_map(over).collect();
    let path = folder.join(format!("{kind}.bmp"));
    if let Err(e) = crate::platform::mac::display::save_bmp_bgra(&path, &pixels, PICTURE.0 * SCALE, PICTURE.1 * SCALE) {
        eprintln!("gorky17: warning: can't save {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_figure_fills_the_room_below_the_name() {
        let at = |x: f32, y: f32, z: f32| Vertex { x, y, z, ..Vertex::default() };
        let size = (PICTURE.0 * SCALE, PICTURE.1 * SCALE);
        let (scale, shift) = fit([at(100.0, 50.0, 0.4), at(110.0, 90.0, 0.6)].into_iter(), size, 1.0).unwrap();
        let place = |v: [f32; 3]| -> [f32; 3] { std::array::from_fn(|i| v[i] * scale[i] + shift[i]) };
        let (top, foot) = (place([100.0, 50.0, 0.4]), place([110.0, 90.0, 0.6]));
        let margin = MARGIN * SCALE as f32;
        assert!((top[1] - ABOVE_IT * SCALE as f32).abs() < 0.01 && (foot[1] - (size.1 as f32 - margin)).abs() < 0.01);
        assert!((top[0] + foot[0] - size.0 as f32).abs() < 0.01 && scale[0] == scale[1]);
        assert!((top[2] - 0.05).abs() < 1e-4 && (foot[2] - 0.95).abs() < 1e-4);
        assert!(fit(std::iter::empty(), size, 1.0).is_none());
    }

    #[test]
    fn a_smaller_figure_leaves_room() {
        // The same figure in two locations: another scale of the view and of its characters.
        let turned = |s: f32| [0.0, 0.0, s, s, 0.0, 0.0, 0.0, s, 0.0];
        let small = share(0.1 * 0.0057 * FILLS / 2.0, turned(0.0057), 0.1);
        assert!((small - 0.5f32.powf(SMALLER)).abs() < 1e-4 && (small - share(0.002 * FILLS / 2.0, turned(0.002), 1.0)).abs() < 1e-4);
        assert_eq!((share(0.0057 * FILLS * 1.001, turned(0.0057), 1.0), share(0.0057 * FILLS * 4.0, turned(0.0057), 1.0), share(1.0, [0.0; 9], 1.0)), (1.0, 1.0, 1.0));
        // It is in the middle of the room below the name.
        let at = |x: f32, y: f32| Vertex { x, y, z: 0.5, ..Vertex::default() };
        let size = (PICTURE.0 * SCALE, PICTURE.1 * SCALE);
        let figure = || [at(100.0, 50.0), at(140.0, 90.0)].into_iter();
        let ((full, _), (half, shift)) = (fit(figure(), size, 1.0).unwrap(), fit(figure(), size, 0.5).unwrap());
        assert!((half[0] - full[0] / 2.0).abs() < 1e-3 && (120.0 * half[0] + shift[0] - size.0 as f32 / 2.0).abs() < 0.01);
        assert!((70.0 * half[1] + shift[1] - (size.1 as f32 + (ABOVE_IT - MARGIN) * SCALE as f32) / 2.0).abs() < 0.01);
    }

    #[test]
    fn the_picture_is_shot_from_as_far_as_the_figure_is_large() {
        // In a frame 600 wide the far shot's pixel is 2 · tan 30° · 30 / 600 units.
        let unit = 0.0577_350_3;
        let shot = closer([290.0, 180.0, 0.0], [330.0, 260.0, 1.0], [600.0, 480.0]);
        assert!((shot.size - 80.0 * unit).abs() < 1e-4 && (shot.distance - AWAY * shot.size).abs() < 1e-4);
        assert!((shot.middle[0] - 10.0 * unit).abs() < 1e-4 && (shot.middle[1] - 20.0 * unit).abs() < 1e-4);
    }

    #[test]
    fn a_figure_faces_the_camera() {
        // The world's x and y straight on the view's x and z.
        let m = [[2.0, 0.0], [0.0, 2.0]];
        assert!((facing(m, [0.0, 1.0], 0.0).unwrap() - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        // Turned to the picture's left, which is -x for a camera at +z.
        let angle = facing(m, [0.0, 1.0], 0.5).unwrap();
        assert!(angle.cos() < 0.0 && angle.sin() > 0.0);
        // Axes swapped, as a map may lie.
        assert!(facing([[0.0, 1.0], [1.0, 0.0]], [0.0, 1.0], 0.0).unwrap().abs() < 1e-6);
        assert!(facing([[0.0; 2]; 2], [0.0, 1.0], 0.0).is_none());
    }

    #[test]
    fn a_half_covered_pixel_keeps_its_colour() {
        let d = detail(&[[50, 100, 25, 127], [0, 0, 0, 255]], (2, 1));
        let (colour, shape) = d.ready.unwrap();
        assert_eq!((&colour[..3], shape[0]), (&[99u8, 199, 49][..], 128));
        assert_eq!((shape[4], d.frame.pixels[1]), (0, None));
    }
}
