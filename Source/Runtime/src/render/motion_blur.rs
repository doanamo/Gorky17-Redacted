//! motion_blur.rs: what moves in 3D (characters, the weapons in their hands, animated scenery)
//! blurred along its motion, as a film camera's open shutter blurs it (`Runtime/Motion.md`, "The
//! motion blur"; `--no-object-motion-blur` turns it off).
//!
//! **The motion:** each mesh part's points are kept from one drawing to the next, in the world
//! (`note_part`: model to world is WORLD_TRANSFORM's inverse of MESH_TRANSFORM), so a point's
//! motion holds its character's walk and turn and its pose alike. Both places go through the
//! camera as it is now: the difference is the motion on the screen without the camera's own. It is
//! taken per tick of the game (not per frame) and shortened to the shutter's time (`SHUTTER`), so
//! the blur is as long at any frame rate.
//!
//! **The camera:** the scenery is a picture and stays sharp, so what stands still in the world must
//! too while the camera moves. But a character the camera follows stands still on the screen, and
//! blurring it by its walk would smear what the eye rests on. So of the camera's motion as much is
//! added as brings the body nearest to standing still (`toward_still`): all of it for the followed
//! one, whose swinging legs are still blurred, none for one that stands. The camera sets off, turns and
//! stops later than whom the player walks with, though, and the eye stays on that one all the same: its
//! whole way and turn are taken off, which leaves its pose's motion (`carried`). Not in a cutscene,
//! where the game draws no cursor (`cursor::visible`): the active hero is one of the cast there.
//!
//! **The draws:** at the part's draw (`note_draw`) every vertex, those the smoothing made too
//! (`models::Source`), gets its motion. They are gathered, with the longest motion near each tile of the
//! picture (`Tiles`), until the bodies, shadows and mist are done (`pass`): then the renderer draws
//! the motions and blurs the twin along them (renderer/motion_blur.rs, motion_blur.metal). What
//! the game draws later (texts, effects, the interface) is not blurred.

use crate::game::motion::characters;
use crate::platform::mac::cursor;
use crate::render::models::{Face, QuickMap, SmoothModel, Source, Transform, vertex_cache};
use crate::render::renderer::Vertex;
use crate::render::shadows::map::{SCREEN_DEPTH, inverse3, transform_values};
use crate::render::zoom::View;
use bridge::Place;
use bridge::models::{PERSPECTIVE, PERSPECTIVE_SCALE, WORLD_TRANSFORM, is_mesh_index_list};
use bridge::renderer::{PROJECTION_HEIGHT, PROJECTION_WIDTH};
use bridge::windows::directx::D3DRENDERSTATE_ALPHABLENDENABLE;
use bridge::world::WorldObject;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// How long the shutter is open, in ticks (30 a second): half of a film's 24th of a second.
const SHUTTER: f64 = 30.0 / 48.0;
/// The longest blur, in game pixels, and the side of a tile: a blur reaches half its length to
/// either side, so never past the next tile. The fastest blows would be twice as long: a claw
/// smeared that far is too faint to see what hits.
const LONGEST: f32 = 2.0 * TILE;
pub const TILE: f32 = 15.0;
/// A part none of whose points is blurred further than this (game pixels) is left sharp.
const LEAST: f32 = 0.5;
/// Ticks between two drawings: past the most, what was drawn last says nothing of the motion now;
/// a shorter time than the least is taken as that, or rounding would count as speed.
const MOST_TICKS: f64 = 4.0;
const LEAST_TICKS: f64 = 0.2;
/// A body that moves further in a tick (game pixels) was placed somewhere (`characters.rs`, `JUMP`),
/// and so was a camera.
const JUMP: f32 = 64.0;

/// The time and the camera of a drawing.
#[derive(Clone, Copy)]
struct Moment {
    ticks: f64,
    view: View,
    shift: [f32; 2],
}

/// A part's points in the world as last drawn, by their position index, and its model's turn and origin.
struct Kept {
    frame: u64,
    places: Vec<[f32; 3]>,
    turn: [f32; 9],
    origin: [f32; 3],
}

/// The part being drawn, if it moves: per face, its corners' vertex indices and motions.
struct Moving {
    faces: Vec<([u32; 3], [[f32; 2]; 3])>,
    /// Per position index its motion.
    motions: Vec<[f32; 2]>,
}

/// A part's triangles as they are drawn (`note_draw`).
pub enum Drawn<'a> {
    /// Vertices, their indices, and where the smoothing took them from, if it made them; else they
    /// are the game's own, found through its vertex cache.
    Mesh(&'a [Vertex], Option<&'a [u16]>, Option<&'a [Source]>),
    /// The GPU works them out.
    Model(&'a Rc<SmoothModel>),
}

/// A model of the frame's blur the GPU works out: per position index its motion, and the world's
/// shift on the screen.
pub struct MovingModel {
    pub model: Rc<SmoothModel>,
    pub motions: Vec<[f32; 2]>,
    pub shift: [f32; 2],
}

/// A vertex as `vertex_motion` reads it: its place as `Vertex` has it, and its motion while the
/// shutter is open, both in game pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionVertex {
    pub place: [f32; 4],
    pub motion: [f32; 2],
}

/// The longest motion in each tile of the picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tiles {
    pub cols: usize,
    pub rows: usize,
    pub motions: Vec<[f32; 2]>,
    /// Their lengths.
    lengths: Vec<f32>,
}

/// A vertex for `Tiles::mark`, worked out once for all its triangles: its tile and how long its
/// motion is.
#[derive(Clone, Copy)]
struct Mark {
    col: u16,
    row: u16,
    length: f32,
}

/// What the renderer needs for a frame's blur.
pub struct Frame {
    pub vertices: Vec<MotionVertex>,
    pub indices: Vec<u32>,
    pub models: Vec<MovingModel>,
    pub tiles: Tiles,
    /// The part of the picture the blur can reach (left, top, right, bottom; game pixels).
    pub bounds: [f32; 4],
}

#[derive(Default)]
struct State {
    frame: u64,
    now: Option<Moment>,
    before: Option<Moment>,
    /// Whether the frame's bodies are being drawn: from `before_draw` to `pass`.
    drawing: bool,
    /// The parts by their object, face list and which of the object's such parts it is.
    kept: QuickMap<(Option<WorldObject>, Place, u32), Kept>,
    /// How often a part was drawn this frame for the same object (a model it has two of).
    times: QuickMap<(Option<WorldObject>, Place), u32>,
    part: Option<Moving>,
    vertices: Vec<MotionVertex>,
    indices: Vec<u32>,
    models: Vec<MovingModel>,
    tiles: Tiles,
    /// `note_draw`'s, kept for its room.
    marks: Vec<Mark>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn on() -> bool {
    let s = crate::state();
    s.object_motion_blur && s.object_motion_blur_strength > 0.0 && s.direct3d && !crate::render::original_look::drawing() && !crate::render::enemy_pictures::recording()
}

/// Whether the parts drawn now are to be noted (`note_part`).
pub fn wanted() -> bool {
    on() && STATE.with_borrow(|s| s.drawing)
}

/// Before each drawing of the location, with its camera in place (camera.rs): the tick, the
/// fraction of the next one, and the world's shift.
pub fn before_draw(tick: u32, fraction: f32, shift: Option<[f32; 2]>) {
    if !on() {
        return;
    }
    STATE.with_borrow_mut(|s| {
        let fraction = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
        s.before = s.now.replace(Moment { ticks: tick as f64 + fraction as f64, view: View::now(), shift: shift.unwrap_or_default() });
        s.frame += 1;
        s.drawing = true;
        s.times.clear();
        s.part = None;
        s.vertices.clear();
        s.indices.clear();
        s.models.clear();
        s.tiles.clear(crate::game::widescreen::width() as f32);
        // Parts of what is gone, or was not in view for long.
        let frame = s.frame;
        if s.kept.len() > 1024 {
            s.kept.retain(|_, k| k.frame + 1 >= frame);
        }
    });
}

fn apply(m: &[f32; 9], t: [f32; 3], p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| m[3 * r] * p[0] + m[3 * r + 1] * p[1] + m[3 * r + 2] * p[2] + t[r])
}

fn multiplied(a: &[f32; 9], b: &[f32; 9]) -> [f32; 9] {
    std::array::from_fn(|i| (0..3).map(|k| a[3 * (i / 3) + k] * b[3 * k + i % 3]).sum())
}

/// What `f32::hypot` gives, to the bit, without its call into the C library.
fn length([x, y]: [f32; 2]) -> f32 {
    let (x, y) = (x as f64, y as f64);
    (x * x + y * y).sqrt() as f32
}

/// The world to the screen, as the camera is now (`screen_to_camera`, render/shadows/map.rs, the
/// other way).
struct Screen {
    turn: [f32; 9],
    move_by: [f32; 3],
    half: [f32; 2],
    /// The perspective camera's scale.
    k: Option<f32>,
}

impl Screen {
    fn at(&self, world: [f32; 3]) -> [f32; 2] {
        let [x, y, z] = apply(&self.turn, self.move_by, world);
        let scale = SCREEN_DEPTH * self.k.map_or(1.0, |k| k / z);
        [self.half[0] * (1.0 + x * scale), self.half[1] * (1.0 - y * scale)]
    }
}

/// How much of the camera's motion on the screen to add to a body's own, 0 to 1: what brings it
/// nearest to standing still there.
fn toward_still(own: [f32; 2], camera: [f32; 2]) -> f32 {
    let square = camera[0] * camera[0] + camera[1] * camera[1];
    if square < 1e-4 { 0.0 } else { (-(own[0] * camera[0] + own[1] * camera[1]) / square).clamp(0.0, 1.0) }
}

/// Where a point at `from` in the world, of a body placed by `before` (model to world: turn and origin), would be
/// had the body stood as `now` places it already, in the same pose. None for a body flattened to nothing.
fn carried(before: (&[f32; 9], [f32; 3]), now: (&[f32; 9], [f32; 3])) -> Option<impl Fn([f32; 3]) -> [f32; 3]> {
    let turn = multiplied(now.0, &inverse3(before.0)?.0);
    let (was, is) = (before.1, now.1);
    Some(move |from: [f32; 3]| apply(&turn, is, std::array::from_fn(|k| from[k] - was[k])))
}

/// A motion as long as the blur may be at most.
fn shortened(m: [f32; 2]) -> [f32; 2] {
    let long = length(m);
    if !long.is_finite() {
        return [0.0; 2];
    }
    if long > LONGEST { m.map(|v| v * LONGEST / long) } else { m }
}

/// No part is being drawn (`models::note_part`).
pub fn forget_part() {
    STATE.with_borrow_mut(|s| s.part = None);
}

/// At a mesh part's drawing (`models::note_part`): the part of `object` with the face list `list`.
pub fn note_part(object: Option<WorldObject>, list: Place, faces: &[Face], transform: &Transform) {
    let (world_turn, world_move) = transform_values(WORLD_TRANSFORM);
    let Some((back, _)) = inverse3(&world_turn) else { return };
    let to_world = multiplied(&back, &transform.b);
    let origin = apply(&back, [0.0; 3], std::array::from_fn(|k| transform.tb[k] - world_move[k]));
    let count = faces.iter().flat_map(|f| f.position).max().map_or(0, |m| m as usize + 1);
    if count == 0 || count > 1 << 16 {
        return;
    }
    let mut places = vec![[f32::NAN; 3]; count];
    for (&i, &p) in faces.iter().flat_map(|f| f.position.iter().zip(&f.at)) {
        let kept = &mut places[i as usize];
        if kept[0].is_nan() {
            *kept = apply(&to_world, origin, p);
        }
    }
    let screen = Screen {
        turn: multiplied(&transform.a, &world_turn),
        move_by: apply(&transform.a, transform.ta, world_move),
        half: [PROJECTION_WIDTH.get() as f32 / 2.0, PROJECTION_HEIGHT.get() as f32 / 2.0],
        k: PERSPECTIVE.get().then(|| PERSPECTIVE_SCALE.get()),
    };
    STATE.with_borrow_mut(|s| {
        let time = s.times.entry((object, list)).or_default();
        *time += 1;
        let key = (object, list, *time);
        let before = s.kept.insert(key, Kept { frame: s.frame, places, turn: to_world, origin });
        let kept = &s.kept[&key];
        let (Some(now), Some(last)) = (s.now, s.before) else { return };
        let Some(before) = before.filter(|b| b.frame + 1 == s.frame && b.places.len() == count) else { return };
        let ticks = now.ticks - last.ticks;
        if !(ticks > 0.0 && ticks <= MOST_TICKS) {
            return;
        }
        let ticks = ticks.max(LEAST_TICKS);
        let between = |a: [f32; 2], b: [f32; 2]| [b[0] - a[0], b[1] - a[1]];
        let at = screen.at(kept.origin);
        let own = between(screen.at(before.origin), at);
        let far = JUMP * ticks as f32;
        if !(length(own) <= far) {
            return;
        }
        // Where the map's point now under the body was before, and how far the camera moved it.
        let was = {
            let map = now.view.map_point([at[0] - now.shift[0], at[1] - now.shift[1]]);
            let [x, y] = last.view.screen_point(map);
            [x + last.shift[0], y + last.shift[1]]
        };
        let camera = Some(between(was, at)).filter(|c| length(*c) <= far).unwrap_or_default();
        // In a cutscene (no cursor) the player walks with no one, and the camera may be on others.
        let followed = object.is_some() && object == characters::walker() && cursor::visible();
        let carry = if followed { carried((&before.turn, before.origin), (&kept.turn, kept.origin)) } else { None };
        let share = if carry.is_some() { 0.0 } else { toward_still(own, camera) };
        let open = (SHUTTER / ticks) as f32 * crate::state().object_motion_blur_strength;
        let mut most = 0.0f32;
        let motions: Vec<[f32; 2]> = kept
            .places
            .iter()
            .zip(&before.places)
            .map(|(&to, &from)| {
                let from = carry.as_ref().map_or(from, |carry| carry(from));
                let m = between(screen.at(from), screen.at(to));
                let m = shortened([(m[0] + share * camera[0]) * open, (m[1] + share * camera[1]) * open]);
                most = most.max(length(m));
                m
            })
            .collect();
        if crate::state().object_motion_blur_debug >= 2 {
            eprintln!("gorky17: motion blur: frame {} object {} part {list:#x} at {:.1},{:.1} ticks {ticks:.3} own {:.3},{:.3} camera {:.3},{:.3} share {share:.2} followed {followed} longest {most:.2}", crate::state().ddraw.frames, crate::render::shadows::map::object_hex(object), at[0], at[1], own[0], own[1], camera[0], camera[1]);
        }
        if most > LEAST {
            s.part = Some(Moving { faces: faces.iter().map(|f| (f.vertex, f.position.map(|i| motions[i as usize]))).collect(), motions });
        }
    });
}

/// At a Direct3D draw (ddraw.rs), with the triangles as they are drawn: if it is the noted part's
/// (the first draw after it, from the game's index list), its vertices' motions are gathered.
/// A see-through one is left out: what shows through it moves otherwise.
pub fn note_draw(kind: u32, drawn: Drawn, index_at: u32, states: &BTreeMap<u32, u32>) {
    STATE.with_borrow_mut(|s| {
        let Some(part) = s.part.take() else { return };
        let Some(now) = s.now else { return };
        let see_through = states.get(&D3DRENDERSTATE_ALPHABLENDENABLE).copied().unwrap_or(0) != 0;
        if see_through || kind != 4 || !is_mesh_index_list(index_at) || crate::game::motion::facing_arrows::drawing() {
            return;
        }
        let (vertices, indices, sources) = match drawn {
            Drawn::Mesh(vertices, Some(indices), sources) => (vertices, indices, sources),
            Drawn::Mesh(_, None, _) => return,
            Drawn::Model(model) => return s.note_model(model, part, now.shift),
        };
        if indices.iter().any(|&i| i as usize >= vertices.len()) {
            return;
        }
        let first = s.vertices.len();
        let moved = |v: &Vertex, motion: [f32; 2]| MotionVertex { place: [v.x + now.shift[0], v.y + now.shift[1], v.z, v.rhw], motion };
        match sources {
            Some(sources) if sources.len() == vertices.len() => s.vertices.extend(vertices.iter().zip(sources).map(|(v, x)| {
                let m = &part.faces[x.face as usize].1;
                moved(v, std::array::from_fn(|k| x.weights[0] * m[0][k] + x.weights[1] * m[1][k] + x.weights[2] * m[2][k]))
            })),
            _ => s.vertices.extend(vertices.iter().zip(drawn_motions(&part, vertices.len(), vertex_cache(vertices.len()))).map(|(v, m)| moved(v, m))),
        }
        let drawn = &s.vertices[first..];
        s.marks.clear();
        s.marks.extend(drawn.iter().map(|v| s.tiles.at(v)));
        for t in indices.chunks_exact(3) {
            let t = [t[0], t[1], t[2]].map(usize::from);
            s.tiles.mark(t.map(|i| s.marks[i]), t.map(|i| drawn[i].motion));
        }
        let first = first as u32;
        s.indices.extend(indices.iter().map(|&i| first + i as u32));
    });
}

/// The motions of the `count` vertices the game drew the part with: its corners' by `drawn_at`
/// (a corner's vertex index to where it was drawn), and the mean of these for the vertices the
/// game made where it cut the part at the screen's edge.
fn drawn_motions(part: &Moving, count: usize, drawn_at: impl Fn(u32) -> Option<u16>) -> Vec<[f32; 2]> {
    let mut motions = vec![None; count];
    for (vertices, corners) in &part.faces {
        for (&v, &m) in vertices.iter().zip(corners) {
            if let Some(i) = drawn_at(v) {
                motions[i as usize] = Some(m);
            }
        }
    }
    let known = motions.iter().flatten().count().max(1) as f32;
    let sum = motions.iter().flatten().fold([0.0; 2], |a, m| [a[0] + m[0], a[1] + m[1]]);
    motions.into_iter().map(|m| m.unwrap_or(sum.map(|v| v / known))).collect()
}

impl State {
    /// A part the GPU works out: its tiles by its faces, whose surface lies about their control
    /// points.
    fn note_model(&mut self, model: &Rc<SmoothModel>, part: Moving, shift: [f32; 2]) {
        for t in model.triangles() {
            let motions = t.map(|(_, position)| part.motions[position as usize]);
            let marks = std::array::from_fn(|k| {
                let ([x, y], motion) = (t[k].0, motions[k]);
                self.tiles.at(&MotionVertex { place: [x + shift[0], y + shift[1], 0.0, 1.0], motion })
            });
            self.tiles.mark(marks, motions);
        }
        self.models.push(MovingModel { model: model.clone(), motions: part.motions, shift });
    }
}

impl Tiles {
    /// For a picture this wide (game pixels), nothing moving in it.
    fn clear(&mut self, width: f32) {
        (self.cols, self.rows) = ((width / TILE).ceil() as usize, (480.0 / TILE).ceil() as usize);
        self.motions.clear();
        self.motions.resize(self.cols * self.rows, [0.0; 2]);
        self.lengths.clear();
        self.lengths.resize(self.cols * self.rows, 0.0);
    }

    /// The tile a vertex lies in, the nearest one off the picture, and its motion's length.
    fn at(&self, v: &MotionVertex) -> Mark {
        let of = |v: f32, count: usize| ((v / TILE).max(0.0) as usize).min(count - 1) as u16;
        Mark { col: of(v.place[0], self.cols), row: of(v.place[1], self.rows), length: length(v.motion) }
    }

    /// A triangle's longest motion (of equal ones the last), in every tile its rectangle touches.
    fn mark(&mut self, [a, b, c]: [Mark; 3], motions: [[f32; 2]; 3]) {
        let (mut long, mut motion) = (a.length, motions[0]);
        for (l, m) in [(b.length, motions[1]), (c.length, motions[2])] {
            if l >= long {
                (long, motion) = (l, m);
            }
        }
        // Most lie within one tile.
        if (a.col, a.row) == (b.col, b.row) && (a.col, a.row) == (c.col, c.row) {
            return self.keep(a.row as usize * self.cols + a.col as usize, long, motion);
        }
        let (left, right) = (a.col.min(b.col).min(c.col) as usize, a.col.max(b.col).max(c.col) as usize);
        for row in a.row.min(b.row).min(c.row) as usize..=a.row.max(b.row).max(c.row) as usize {
            for col in left..=right {
                self.keep(row * self.cols + col, long, motion);
            }
        }
    }

    /// Tile `i`'s longest motion, if `motion` is longer.
    fn keep(&mut self, i: usize, length: f32, motion: [f32; 2]) {
        if length > self.lengths[i] {
            self.lengths[i] = length;
            self.motions[i] = motion;
        }
    }

    /// Each tile with the longest motion of its own and its neighbours', whose blur can reach it
    /// (of equal ones the last), and the rectangle around those something moves in (game pixels);
    /// None when nothing does.
    fn spread(&self) -> Option<(Tiles, [f32; 4])> {
        if !self.lengths.iter().any(|&l| l > LEAST) {
            return None;
        }
        let longer = |a: usize, b: usize| if self.lengths[b] >= self.lengths[a] { b } else { a };
        // The longest of three in a row, then of three such in a column: the tile it is from.
        let beside: Vec<usize> = (0..self.lengths.len())
            .map(|i| {
                let (row, col) = (i / self.cols * self.cols, i % self.cols);
                (col.saturating_sub(1)..=(col + 1).min(self.cols - 1)).map(|c| row + c).reduce(longer).unwrap_or(i)
            })
            .collect();
        let from = (0..self.lengths.len()).map(|i| {
            let (row, col) = (i / self.cols, i % self.cols);
            (row.saturating_sub(1)..=(row + 1).min(self.rows - 1)).map(|r| beside[r * self.cols + col]).reduce(longer).unwrap_or(i)
        });
        let (motions, lengths): (Vec<_>, Vec<_>) = from.map(|i| (self.motions[i], self.lengths[i])).unzip();
        let moving = (0..lengths.len()).filter(|&i| lengths[i] > LEAST).map(|i| (i % self.cols, i / self.cols));
        let [x0, y0, x1, y1] = moving.fold([usize::MAX, usize::MAX, 0, 0], |b, (x, y)| [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)]);
        Some((Tiles { motions, lengths, ..*self }, [x0, y0, x1, y1].map(|v| v as f32 * TILE)))
    }
}

/// After the 3D scene's bodies, their shadows and the mist (render/shadows/penumbra.rs, `upload`): the
/// frame's blur.
pub fn pass() {
    if !wanted() {
        return;
    }
    let frame = STATE.with_borrow_mut(|s| {
        s.drawing = false;
        s.part = None;
        let (tiles, bounds) = s.tiles.spread()?;
        Some(Frame { vertices: std::mem::take(&mut s.vertices), indices: std::mem::take(&mut s.indices), models: std::mem::take(&mut s.models), tiles, bounds })
    });
    let s = crate::state();
    let (Some(frame), Some((target, _))) = (frame, s.ddraw.target_and_depth()) else { return };
    let Some(m) = s.ddraw.metal.as_mut() else { return };
    m.motion_blur_pass(target, &frame);
    // Given back for their room.
    STATE.with_borrow_mut(|s| (s.vertices, s.indices) = (frame.vertices, frame.indices));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertex(x: f32, y: f32, motion: [f32; 2]) -> MotionVertex {
        MotionVertex { place: [x, y, 0.5, 1.0], motion }
    }

    #[test]
    fn a_followed_body_stands_still_and_a_standing_one_stays_sharp() {
        // The camera goes right with the walker: the scenery moves left on the screen.
        assert_eq!(toward_still([5.0, 0.0], [-5.0, 0.0]), 1.0);
        // It goes half as fast: all of it, and the rest of the walk is left.
        assert_eq!(toward_still([10.0, 0.0], [-5.0, 0.0]), 1.0);
        // Faster than the walker: only the walk is taken off.
        assert_eq!(toward_still([5.0, 0.0], [-10.0, 0.0]), 0.5);
        assert_eq!(toward_still([0.0, 0.0], [-10.0, 0.0]), 0.0);
        // The other way: never more blur than its own motion gives.
        assert_eq!(toward_still([5.0, 0.0], [5.0, 0.0]), 0.0);
        assert_eq!(toward_still([5.0, 0.0], [0.0, 0.0]), 0.0);
    }

    #[test]
    fn whom_the_player_walks_with_blurs_by_its_pose_alone() {
        // A quarter turn about z and a step, while a hand goes up by 1.
        let (still, turned) = ([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], [0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        let (was, is) = ([10.0, 0.0, 0.0], [14.0, 3.0, 0.0]);
        let carry = carried((&still, was), (&turned, is)).unwrap();
        let from = apply(&still, was, [2.0, 0.0, 5.0]);
        let to = apply(&turned, is, [2.0, 0.0, 6.0]);
        let from = carry(from);
        assert_eq!([0, 1, 2].map(|k| to[k] - from[k]), [0.0, 0.0, 1.0]);
        assert!(carried((&[0.0; 9], was), (&turned, is)).is_none());
    }

    #[test]
    fn a_blur_has_a_longest_length() {
        assert_eq!(shortened([3.0, 4.0]), [3.0, 4.0]);
        assert!((length(shortened([300.0, 400.0])) - LONGEST).abs() < 1e-3);
        assert_eq!(shortened([f32::NAN, 0.0]), [0.0, 0.0]);
    }

    #[test]
    fn tiles_hold_the_longest_motion_within_reach() {
        let mut tiles = Tiles::default();
        tiles.clear(640.0);
        let mark = |tiles: &mut Tiles, t: [MotionVertex; 3]| tiles.mark(t.map(|v| tiles.at(&v)), t.map(|v| v.motion));
        assert_eq!(tiles.spread(), None);
        mark(&mut tiles, [vertex(100.0, 100.0, [1.0, 0.0]), vertex(101.0, 100.0, [0.0, 6.0]), vertex(100.0, 101.0, [0.0, 0.0])]);
        mark(&mut tiles, [vertex(102.0, 100.0, [2.0, 0.0]); 3]);
        let (spread, bounds) = tiles.spread().unwrap();
        // Tile 6, 6 and those around it.
        assert_eq!(spread.motions.iter().filter(|m| **m == [0.0, 6.0]).count(), 9);
        assert_eq!(bounds, [5.0, 5.0, 8.0, 8.0].map(|v| v * TILE));
        // Off the screen: kept at its edge.
        mark(&mut tiles, [vertex(-50.0, 900.0, [7.0, 0.0]); 3]);
        assert_eq!(tiles.motions[(tiles.rows - 1) * tiles.cols], [7.0, 0.0]);
    }

    #[test]
    fn a_cut_parts_new_vertices_move_as_the_rest_on_average() {
        let part = Moving { faces: vec![([10, 11, 12], [[2.0, 0.0], [4.0, 0.0], [9.0, 9.0]])], motions: Vec::new() };
        let motions = drawn_motions(&part, 3, |v| match v {
            10 => Some(0),
            11 => Some(2),
            _ => None,
        });
        assert_eq!(motions, [[2.0, 0.0], [3.0, 0.0], [4.0, 0.0]]);
    }
}
