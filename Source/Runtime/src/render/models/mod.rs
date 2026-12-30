//! render/models/mod.rs: the characters' 3D models drawn as curved surfaces, sharp edges rounded off
//! (the default; `--no-smooth-models` or `--no-smooth-models` for the game's own;
//! `Runtime/Models.md`, "The models' shapes" and "Which parts are smoothed").
//!
//! **What the game gives:** each mesh part is drawn by `mesh_faces_a` (`f_00446f20`) or
//! `mesh_faces_b` (`f_00447460`): the face list, the face count, a vertex callback. A face has
//! its plane (normal and d) and three corners; a corner has its model-space position, a position
//! index and a vertex index (`models::MeshFace`). The poses are written into the positions before
//! each drawing. The game culls the faces turned from the camera and writes the visible ones'
//! indices, in face order, into its index list, which the next indexed draw
//! uses: drawn triangle t is visible face t, corner for corner (battle repro: every first draw
//! after a part whose triangle count is its visible count; `--log-smooth` counts them).
//! At the screen's edge the game would call `mesh_faces_b`, which cuts the faces against the view
//! planes into fans with new vertices; the hook has `mesh_faces_a` draw a smoothed part instead
//! (`uncut`) and the GPU does the cutting.
//!
//! **How:** `note_part` (from the hooks, before the original runs) keeps the part's faces, which
//! are visible, and its model-to-camera transform (camera = A · (B · p + b) + a, as render/shadows/map.rs).
//! At that draw `refine` replaces its triangles:
//! 1. **Creases:** faces are neighbours across an edge between two position indices (texture seams
//!    split vertices, not positions). An edge is a crease when it has no neighbour (a part's
//!    border), more than one, or the faces bend there by more than the crease angle
//!    (`--smooth-crease`, degrees, default 150).
//! 2. **Normals per corner:** a corner's normal is the angle-weighted average of the face normals
//!    around its position that can be reached without crossing a crease, so a crease splits it.
//! 3. **Curved PN triangles** (Vlachos et al., 2001): each triangle becomes a cubic Bézier patch
//!    from its corners and their normals, cut into `--smooth-level`² triangles (default 3). A
//!    crease edge stays straight, so both faces along it still meet exactly and sharp edges stay
//!    sharp; a smooth edge's curve depends only on its two ends, so it is the same for both faces
//!    (edge points are worked out from the lower position index, bit for bit the same). A
//!    triangle whose three edges are creases is drawn as it was.
//! 4. **Back to the screen:** new points go through the part's transform to camera space and onto
//!    the screen by the draw's own projection, fitted to its vertices (x and y linear in x/z and
//!    y/z with the perspective camera, in x and y with the orthographic one; depth linear in
//!    camera z; 1/w linear in 1/depth). If the fit misses any vertex by more than a little, the
//!    draw stays as the game made it. Colours, specular and texture coordinates are interpolated
//!    across the original triangle.
//!
//! 5. **Shading**: the game's vertex colours are shaded smoothly (`Shade`).
//!
//! Only heroes and fighters are smoothed, by their class, animated scenery named in
//! `SMOOTH_ACTORS`, not the rest of the scenery (`smoothed_object`), and the models named in
//! `SMOOTH_MODELS`, also as items on the ground.
//!
//! Not yet: the shadow map and the characters' own lighting still use the coarse faces
//! (render/shadows/map.rs `mesh_faces`).

mod loop_subdivision;
mod normals;
mod reshape;
mod skin;

pub use loop_subdivision::gpu::{Fixed, SmoothModel};

use crate::render::renderer::Vertex;
use bridge::characters::{BODY_DRAW, body_owner};
use bridge::items::{ITEM_DRAW, ITEM_PULSE_DRAW};
use bridge::location::DRAWING_OBJECT;
use bridge::models::{
    AnimationPlayer, DRAW_NUMBER, DRAWN_PART, FAR_Z, MESH_EYE, MESH_EYE_IS_POINT, MESH_TRANSFORM, MeshFaces, Model, NEAR_Z, VERTEX_CACHE, VERTEX_CACHE_SIZE, VIEW_TRANSFORM,
    is_mesh_index_list, is_mesh_part_draw,
};
use bridge::world::WorldObject;
use bridge::{Place, caller, place};
use std::cell::RefCell;
use std::rc::Rc;

/// A quick hash for the small integer keys here (position ids): the standard SipHash was a fifth
/// of the smoothing's time.
#[derive(Default)]
pub(crate) struct QuickHash(u64);

impl std::hash::Hasher for QuickHash {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b as u64);
        }
    }
    fn write_u32(&mut self, i: u32) {
        self.write_u64(i as u64);
    }
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

pub(crate) type QuickMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<QuickHash>>;

/// One face of the part.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    /// Position indices (of each corner).
    pub position: [u32; 3],
    /// Vertex indices (of each corner): the game's per-draw vertex cache is keyed by them.
    pub vertex: [u32; 3],
    /// Model-space positions.
    pub at: [[f32; 3]; 3],
    /// The game draws it (its cull test: eye · normal (+ d) <= 0).
    pub visible: bool,
    /// Texture coordinates per corner (the same as the game draws),
    /// for drawing a face the game culled (loop_subdivision.rs).
    pub uv: [[f32; 2]; 3],
}

/// Model to camera: camera = A · (B · p + b) + a.
#[derive(Clone, Copy, Debug)]
pub struct Transform {
    pub a: [f32; 9],
    pub ta: [f32; 3],
    pub b: [f32; 9],
    pub tb: [f32; 3],
}

impl Transform {
    #[cfg(test)]
    pub const IDENTITY: Transform = Transform { a: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], ta: [0.0; 3], b: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], tb: [0.0; 3] };

    fn apply(&self, p: [f32; 3]) -> [f32; 3] {
        let m = |m: &[f32; 9], t: [f32; 3], p: [f32; 3]| -> [f32; 3] { std::array::from_fn(|r| m[3 * r] * p[0] + m[3 * r + 1] * p[1] + m[3 * r + 2] * p[2] + t[r]) };
        m(&self.a, self.ta, m(&self.b, self.tb, p))
    }

    /// As one turn and shift: camera = turn · p + shift.
    fn combined(&self) -> ([f32; 9], [f32; 3]) {
        (std::array::from_fn(|i| (0..3).map(|k| self.a[3 * (i / 3) + k] * self.b[3 * k + i % 3]).sum()), self.apply([0.0; 3]))
    }
}

struct Part {
    /// The game's face list (the part's identity for its kept layout).
    list: Place,
    faces: Rc<Vec<Face>>,
    transform: Transform,
    perspective: bool,
    /// Its own sharp-edge angle (degrees) instead of `--smooth-crease`: a model named in
    /// `SMOOTH_MODELS`.
    crease: Option<f32>,
    /// Its level edges' own sharp angle (`Named::ring`).
    ring: Option<f32>,
    /// Its own `--smooth-keep` (Loop), from `SMOOTH_MODELS`.
    keep: Option<f32>,
    /// Texture corners this close joined where faces meet (`weld_uv`), from `SMOOTH_MODELS`.
    weld: Option<f32>,
    /// Loop's corners (`loop_subdivision::build`), from `SMOOTH_MODELS`.
    corner: Option<CornerRule>,
    /// How its spikes are kept (`Named::spike`).
    spike: Option<SpikeRule>,
    /// Its pieces with a shape of their own (`Named::pieces`).
    pieces: &'static [PieceRule],
}

/// Where a vertex of a smoothed part comes from: a face of the part and the weights of its corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub face: u32,
    pub weights: [f32; 3],
}

/// The part last refined and the draw it was refined at (`same_draw`): the effect pass over a
/// model (frozen, electrified; Runtime/Models.md, "Effect passes over a model") draws the same
/// triangles again straight after, with another texture and coordinate set, and must be curved
/// the same way, or the curved body hides it.
struct Repeat {
    part: Rc<Part>,
    draw: u64,
}

/// A part as `--smooth-method loop` keeps it.
struct Subdivided {
    layout: loop_subdivision::LoopLayout,
    /// For the GPU: what no pose changes, and the points with their bones. None where the CPU does it.
    on_gpu: Option<(Rc<Fixed>, skin::Skin)>,
}

/// A part's draw smoothed.
pub enum Smoothed {
    /// Worked out here: its vertices and indices.
    Mesh(Vec<Vertex>, Vec<u16>),
    /// For the GPU to work out (loop_subdivision/gpu.rs).
    Model(Rc<SmoothModel>),
}

impl Smoothed {
    pub fn mesh(self) -> Option<(Vec<Vertex>, Vec<u16>)> {
        match self {
            Smoothed::Mesh(v, i) => Some((v, i)),
            Smoothed::Model(_) => None,
        }
    }
}

thread_local! {
    static PART: RefCell<Option<Rc<Part>>> = const { RefCell::new(None) };
    /// The faces of the mesh about to be drawn, if `note_part` read them (`faces_of`).
    static NOTED: RefCell<Option<(Place, Rc<Vec<Face>>)>> = const { RefCell::new(None) };
    static REPEAT: RefCell<Option<Repeat>> = const { RefCell::new(None) };
    static MODEL: std::cell::Cell<Option<Model>> = const { std::cell::Cell::new(None) };
    static BODY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The model is an item's on the ground.
    static ITEM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// `smoothed_model`'s answers, until the next location.
    static MODELS: RefCell<QuickMap<Place, Option<Named>>> = RefCell::new(QuickMap::default());
    /// The character whose body the model is (`BODY`).
    static BODY_OF: std::cell::Cell<Option<WorldObject>> = const { std::cell::Cell::new(None) };
    /// The rounded layouts of the parts seen, by face list.
    static LAYOUTS: RefCell<QuickMap<Place, Layout>> = RefCell::new(QuickMap::default());
    /// `--smooth-method loop`: each part's subdivision, by its face list.
    static LOOP_LAYOUTS: RefCell<QuickMap<Place, Subdivided>> = RefCell::new(QuickMap::default());
    /// What animates the model about to be drawn (`note_model`).
    static PLAYER: std::cell::Cell<Option<AnimationPlayer>> = const { std::cell::Cell::new(None) };
    /// `--log-smooth`: parts refined, draws left (no match, no fit), triangles in and out, time,
    /// parts at the screen's edge drawn uncut.
    static COUNTS: RefCell<[u64; 7]> = const { RefCell::new([0; 7]) };
}

fn on() -> bool {
    let s = crate::state();
    (s.smooth_models || s.wireframe_characters) && s.direct3d
}

/// `--wireframe-characters`: whether this Direct3D draw is a character part's (the first draw
/// after `note_part` found one, from the game's index list): ddraw.rs then draws it as lines.
/// Called before `refine`, which takes the part.
/// Like `refine`, only a draw with one triangle per visible face (a part with nothing visible
/// draws nothing, and the next draw, the battle grid's marker, must not count as its).
pub fn wireframe_draw(kind: u32, indices: Option<&[u16]>, index_at: u32) -> bool {
    // index_at: where the draw's indices are (ddraw.rs passes the call's argument).
    crate::state().wireframe_characters
        && !crate::game::motion::facing_arrows::drawing()
        && kind == 4
        && is_mesh_index_list(index_at)
        && PART.with_borrow(|p| p.as_ref().is_some_and(|p| indices.is_some_and(|i| i.len() == 3 * p.faces.iter().filter(|f| f.visible).count())))
}

/// From the hook on `object_draw` (f_0044d310), before it draws: the model whose parts follow,
/// and whether it is a character's own body (drawn by `character_draw_model`, f_0042a080, from
/// `characters::BODY_DRAW`), and whose, or an item's on the ground. The weapon in a character's
/// hands is drawn from elsewhere and left alone (weapons, mostly right angles, come out inflated).
pub fn note_model(model: Model, player: Option<AnimationPlayer>) {
    reshape::apply(model);
    if crate::state().study_skeleton {
        loop_subdivision::skeleton_study::note_player(player);
    }
    if on() || crate::render::motion_blur::wanted() {
        let from = caller();
        PLAYER.set(player);
        MODEL.set(Some(model));
        BODY.set(from == BODY_DRAW);
        ITEM.set(from == ITEM_DRAW || from == ITEM_PULSE_DRAW);
        BODY_OF.set(if BODY.get() { body_owner().map(|c| c.object()) } else { None });
        if crate::state().log_smooth {
            log_model(model, from);
        }
    }
}

/// `--log-smooth`: a model, once: its name, where it is drawn from (`BODY_DRAW` for a character's
/// own) and its parts' names (e.g. Sullivan's `czapka_brk4`, his cap).
fn log_model(model: Model, from: bridge::Caller) {
    thread_local! {
        static SEEN: RefCell<QuickMap<Place, ()>> = RefCell::new(QuickMap::default());
    }
    if SEEN.with_borrow_mut(|s| s.insert(place(model), ()).is_some()) {
        return;
    }
    let count = model.part_count().get();
    eprintln!("gorky17: smooth: model {:#x} {:?} parts {count} drawn from {from:#x}", place(model), model_name(Some(model)));
    let Some(parts) = model.parts().get_checked() else { return };
    if count > 64 {
        return;
    }
    let names: Vec<String> = (0..count).map(|i| short(parts.part(i).name().to_string_lossy())).collect();
    eprintln!("gorky17: smooth:   parts {names:?}");
}

fn short(name: String) -> String {
    name.chars().take(40).collect()
}

fn model_name(model: Option<Model>) -> String {
    model.map_or("?".into(), |m| short(m.name().to_string_lossy()))
}

/// At a mesh part's drawing (the hooks on `mesh_faces_a`, `mesh_faces_b`; the original runs
/// after). Only a call from `mesh_part_draw` (f_004c65c0, called only from `object_draw`) is a
/// part's draw: eleven other routines (enemy attack effects, the facing arrows) call them for
/// their own meshes, never smoothed, whatever model or object was drawn before them.
pub fn note_part(faces: Option<MeshFaces>, count: i32) {
    // The motion blur (render/motion_blur.rs) needs every part, smoothed or not.
    let moving = crate::render::motion_blur::wanted();
    if !on() && !moving {
        return;
    }
    if crate::state().log_smooth {
        log_object(count);
    }
    REPEAT.set(None);
    PART.set(None);
    NOTED.set(None);
    crate::render::motion_blur::forget_part();
    if !is_mesh_part_draw(caller()) {
        return;
    }
    let object = drawn_object();
    // A character's (or named actor's) own model, not the weapon in its hands; of the items only
    // the models named.
    let named = named_model();
    let smoothed = on() && (named.is_some() || BODY.get() && smoothed_object(object));
    if !smoothed && !moving {
        return;
    }
    let Some(part) = read_part(faces, count) else { return };
    NOTED.set(Some((part.list, part.faces.clone())));
    if moving {
        crate::render::motion_blur::note_part(object, part.list, &part.faces, &part.transform);
    }
    if smoothed {
        PART.set(Some(Rc::new(Part { crease: named.and_then(|x| x.crease), ring: named.and_then(|x| x.ring), keep: named.and_then(|x| x.keep), weld: named.and_then(|x| x.weld), corner: named.and_then(|x| x.corner), spike: named.and_then(|x| x.spike), pieces: named.map_or(&[], |x| x.pieces), ..part })));
    }
}

/// Whether the part noted (`note_part`), at the screen's edge, is to be drawn uncut: the game would
/// cut its faces against the view planes (`mesh_faces_b`), and `refine` needs them whole. Cut they
/// also lack the lit corners beyond the edge. Only the planes at the sides are left to the GPU: a
/// part reaching past the near or the far one is still cut, and drawn as the game makes it.
pub fn uncut() -> bool {
    let near = NEAR_Z.get() as f32;
    let whole = PART.with_borrow(|p| p.as_ref().is_some_and(|p| between_planes(&p.faces, &p.transform, near)));
    if whole && crate::state().log_smooth {
        COUNTS.with_borrow_mut(|c| c[6] += 1);
    }
    whole
}

/// Whether every corner of the faces lies between the near plane (`near`, camera z) and the far one.
fn between_planes(faces: &[Face], transform: &Transform, near: f32) -> bool {
    faces.iter().flat_map(|f| f.at).all(|p| (FAR_Z..=near).contains(&transform.apply(p)[2]))
}

/// The settings of the model drawing, a body's or an item's, if it is named in `SMOOTH_MODELS`.
fn named_model() -> Option<Named> {
    MODEL.get().filter(|_| BODY.get() || ITEM.get()).and_then(smoothed_model)
}

/// The object whose part is drawn: for a character's body the character itself (`BODY_OF`),
/// else the location's current object. The location sets that only in its main drawing pass
/// (`location_frame`, f_004205b0, and only with shadows on); a dying enemy's fade-out is drawn in
/// the later pass (`character_status_draw`, f_004dc700, then `character_draw_fading`,
/// f_0042a620), where the current object still names the main pass's last object (an item on
/// the ground, say), and the fading body went unsmoothed.
fn drawn_object() -> Option<WorldObject> {
    if BODY.get() && BODY_OF.get().is_some() { BODY_OF.get() } else { DRAWING_OBJECT.get() }
}

/// Whether the object drawing is smoothed: a hero or fighter (`WorldObject::is_fighter`), or
/// animated scenery (`.act`, `is_actor`) whose name starts with one of `SMOOTH_ACTORS`. An
/// actor's answer is kept per object (and what names it), so its name is looked up once.
fn smoothed_object(object: Option<WorldObject>) -> bool {
    thread_local! {
        static ACTORS: RefCell<QuickMap<(WorldObject, Option<bridge::script::ScriptInstance>), bool>> = RefCell::new(QuickMap::default());
    }
    let Some(object) = object else { return false };
    if object.is_fighter() {
        return true;
    }
    if !object.is_actor() {
        return false;
    }
    let key = (object, object.script().get());
    if let Some(answer) = ACTORS.with_borrow(|a| a.get(&key).copied()) {
        return answer;
    }
    let name = object.name_text();
    let answer = SMOOTH_ACTORS.iter().any(|x| name.starts_with(x));
    if crate::state().log_smooth {
        eprintln!("gorky17: smooth: actor {:#x} name {name:?} smoothed {answer}", place(object));
    }
    ACTORS.with_borrow_mut(|a| a.insert(key, answer));
    answer
}

/// `--log-smooth`: each object drawing meshes, once: its id, name (its class's name method),
/// whether it is smoothed, and its part's face count (to tell which objects are
/// crates).
fn log_object(faces: i32) {
    thread_local! {
        static SEEN: RefCell<QuickMap<(Option<WorldObject>, i32), ()>> = RefCell::new(QuickMap::default());
    }
    let object = drawn_object();
    if SEEN.with_borrow_mut(|s| s.insert((object, faces), ()).is_some()) {
        return;
    }
    let Some(o) = object else {
        eprintln!("gorky17: smooth: object 0x0 (none) faces {faces}");
        return;
    };
    let smoothed = named_model().is_some() || BODY.get() && smoothed_object(object);
    let name = o.name_text();
    let model = MODEL.get();
    eprintln!(
        "gorky17: smooth: object {:#x} kind {} name {name:?} smoothed {smoothed} faces {faces} from {:#x} model {} {:?}",
        place(o),
        o.id().get(),
        caller(),
        model.map_or("0x0".into(), |m| format!("{:#x}", place(m))),
        model_name(model)
    );
}

/// Animated scenery (`.act` files, `actor_create`, f_00421cf0) is left alone unless its name
/// starts with one of `SMOOTH_ACTORS` (some are creatures or rounded things, others may be flat
/// panels). `--log-smooth` prints each actor's name once.
// The game's 44 actors (Tools/Analysis/Scripts/ListActors.py, from each location's other.dat):
// the people and creatures are smoothed: the singing mutant, the thieves
// (`thief_a`, `thief_b`), the hounds (`01ps_hound1`, `2`), the NATO soldiers (`nato1`..`5` in the
// museum, `l_nato1`..`5` in the laboratory's cutscene), the Spetsnaz (`specnaz1`..`7`), the
// corpses (`01ps_trup1`, `05ge_a_corpse1`, `05in_a_corpse1`); and the pontoon.
// Props stay as they are: pipes, logs, machines (`automat`), barriers, bathtubs, smoke.
const SMOOTH_ACTORS: [&str; 10] = ["ponton", "singingmutant", "thief_", "01ps_hound", "nato", "l_nato", "specnaz", "01ps_trup", "05ge_a_corpse", "05in_a_corpse"];

/// Which points stay put as corners in Loop subdivision (`loop_subdivision::build`).
#[derive(Clone, Copy)]
struct CornerRule {
    /// A point on two sharp edges that turn by more than this (degrees) stays put,
    turn: f32,
    /// in a shell (faces joined by shared points) of at most this many faces.
    most_faces: usize,
    /// Such a corner this close to a border point of a larger shell moves with it.
    follow: f32,
}

/// Which points stay put as spikes' in Loop subdivision.
#[derive(Clone, Copy)]
struct SpikeRule {
    /// Those whose edges all run within this many degrees of their middle.
    most: f32,
    /// The spikes also keep their width up to the point, instead of narrowing toward it.
    full: bool,
}

/// Faces of a model smoothed in Loop subdivision by a rule of their own, amid others that are not.
#[derive(Clone, Copy)]
struct PieceRule {
    /// They are the faces wholly in this part of the texture (least u and v, most u and v).
    texture: [f32; 4],
    /// Their edges are sharp from this angle (degrees), also those shared with other faces.
    crease: f32,
    shape: PieceShape,
}

#[derive(Clone, Copy, PartialEq)]
enum PieceShape {
    /// Its points stay put: it keeps its flat sides and its corners.
    Block,
    /// A block whose edges and corners are rounded off a little: a block in the first step, smooth
    /// from the second, its points that lie on each other joined, as a tube's.
    SoftBlock,
    /// Rounded, its points that lie on each other joined: the seam of its texture along a side
    /// would else be two borders, and the side an edge.
    Tube,
}

impl PieceRule {
    fn has(&self, face: &Face) -> bool {
        let [left, top, right, bottom] = self.texture;
        face.uv.iter().all(|&[u, v]| (left..=right).contains(&u) && (top..=bottom).contains(&v))
    }
}

/// A model smoothed with settings of its own (`SMOOTH_MODELS`; None: the general one).
#[derive(Clone, Copy)]
struct Named {
    /// The start of its name.
    name: &'static str,
    /// Its sharp-edge angle (degrees; `--smooth-crease`).
    crease: Option<f32>,
    /// Level edges (the same model height, y, at both ends) are sharp from this angle (degrees;
    /// None: as the others).
    ring: Option<f32>,
    /// Loop's size correction (`--smooth-keep`).
    keep: Option<f32>,
    /// Texture corners this close joined where faces meet (`weld_uv`; None: not joined).
    weld: Option<f32>,
    /// Loop's corners (None: moved along their edges).
    corner: Option<CornerRule>,
    /// How its spikes are kept (None: rounded off).
    spike: Option<SpikeRule>,
    /// Its pieces with a shape of their own.
    pieces: &'static [PieceRule],
}

/// Garcia's pieces that are not flesh, told by their part of the texture, as a pose moves everything
/// else: rounded off as the rest, his feet's cement blocks (one shell with his legs) looked like
/// boots and his gun like a balloon. The cement blocks keep their shape;
/// the gun's body, the belt (two boxes, one half inside the other) and the handle (an angular bar)
/// only get soft edges: the edges bend 47° and more, the folds within a side at most 18°. Rounded
/// off whole, the belt swells and shows through the body. The barrel, five-sided (72° apart) with a
/// flat end (95°), is a tube.
const GARCIA_PIECES: &[PieceRule] = &[
    PieceRule { texture: [0.56, 0.24, 1.01, 0.44], crease: 40.0, shape: PieceShape::Block },
    // The soles.
    PieceRule { texture: [0.88, 0.42, 1.01, 0.52], crease: 40.0, shape: PieceShape::Block },
    // The gun's body, the ammunition belt at its side, its handle and its barrel.
    PieceRule { texture: [0.31, 0.24, 0.615, 0.54], crease: 40.0, shape: PieceShape::SoftBlock },
    PieceRule { texture: [0.62, 0.42, 0.835, 0.66], crease: 40.0, shape: PieceShape::SoftBlock },
    PieceRule { texture: [0.32, 0.545, 0.54, 0.67], crease: 40.0, shape: PieceShape::SoftBlock },
    PieceRule { texture: [0.8, 0.5, 0.995, 0.75], crease: 80.0, shape: PieceShape::Tube },
];

/// The Medusa's upper pair of arms, the long ones over her shoulders, told by their part of the
/// texture: angular limbs of three to five sides with one ring of points at each joint, so rounded off
/// as the rest each bent into one curve, like a hose. They only get soft edges. Sharp from 5°, so
/// every bend counts, whatever the pose of the first drawing: from 25° and more a side
/// shows through at the elbow. Two parts, as one around both would take in a face of the body and
/// some of the feet.
const MEDUSA_PIECES: &[PieceRule] = &[
    PieceRule { texture: [0.42, 0.395, 0.65, 0.69], crease: 5.0, shape: PieceShape::SoftBlock },
    PieceRule { texture: [0.5, 0.26, 1.0, 0.602], crease: 5.0, shape: PieceShape::SoftBlock },
];

/// Models smoothed whatever their object's class, by the start of their name, each with its own
/// settings: `beczka` (Polish: barrel), the exploding barrels in battles (the crates'
/// class, `.obs`, e.g. `05g3_barrel1`); 60°: their sides (about
/// 50° apart) round into a cylinder, their rims (90°) stay edges, rounded along a band.
/// Also models whose large plates swell when curved past 90° (the default `--smooth-crease` is
/// 150°, so boxes such as boots round off): `sfinks`, the sphinx (`01b_sfinks`: else its head
/// and hind paws grow and their texture stretches), with Loop's size correction at one round
/// (`--smooth-keep`; at three its large convex head still grows a little).
/// The pontoon (`ponton`, the inflatable boat at the port): its tubes, collars and floor are open
/// shells whose rings and outline are coarse (sides up to 15 units long). Its collars' and
/// floor's borders turn 80–100° at their corners, which moved along the border were cut off
/// while the size correction pushed the rest out past the sides, so they stay put (corners past
/// 75°; its rings turn at most 72° and round off). Not the hull's (150 faces; the collars and
/// floor have at most 22): faces missing on its underside leave it a jagged border that turns up to
/// 108°, and those points, kept, stuck out of the rounded tube at both ends. The
/// collars' outer ends lie within 2 units of that border and move with it, or they would stand off
/// the hull. And a surface made to pass through its corners
/// bowed out between them, past its ends and long sides (none shrank it inside them), so the
/// size correction is half a round.
/// The barrel's texture corners also disagree by up to 0.013 where its faces meet (an artist's
/// slips; its real seams are 0.1 and more apart): on facets the jumps read as edges, on the
/// curved sides as broken bands, so corners within 0.02 are joined (`weld_uv`).
/// The Hornet impales with its sting (`hornet`), which was rounded off to a blunt nose: the points
/// of the sting and the feet (edges 9–13° from their middle; the next sharpest is at 48°) stay put.
/// The Judge (`@#judge2`; his children are another model) has spikes on his back, shoulder and arm
/// (edges 6–22° from their middle) and on the mace (19–26°; the next points are at 30° and more).
/// Most have three sides, so slim that with the point alone kept they were needles: they keep
/// their width too. The Hornet's feet would end blunt with it.
/// The oxygen cylinders (`butlatlen`, an item in the port): two six-sided bottles. 80°: their sides
/// (60° apart) round, their bottoms (90°) stay edges; and level edges from 30°, or the shoulders
/// (45°) and necks (67°) swell into a dome, and with less size correction the bottles thin out.
/// Garcia (`garcia`) has pieces that are no part of a body (`GARCIA_PIECES`), the Medusa (`medusa`)
/// angular arms (`MEDUSA_PIECES`).
const SMOOTH_MODELS: [Named; 8] = [
    Named { name: "beczka", crease: Some(60.0), ring: None, keep: None, weld: Some(0.02), corner: None, spike: None, pieces: &[] },
    Named { name: "sfinks", crease: Some(90.0), ring: None, keep: Some(1.0), weld: None, corner: None, spike: None, pieces: &[] },
    Named { name: "ponton", crease: None, ring: None, keep: Some(0.5), weld: None, corner: Some(CornerRule { turn: 75.0, most_faces: 40, follow: 2.0 }), spike: None, pieces: &[] },
    Named { name: "hornet", crease: None, ring: None, keep: None, weld: None, corner: None, spike: Some(SpikeRule { most: 25.0, full: false }), pieces: &[] },
    Named { name: "@#judge2", crease: None, ring: None, keep: None, weld: None, corner: None, spike: Some(SpikeRule { most: 28.0, full: true }), pieces: &[] },
    Named { name: "garcia", crease: None, ring: None, keep: None, weld: None, corner: None, spike: None, pieces: GARCIA_PIECES },
    Named { name: "medusa", crease: None, ring: None, keep: None, weld: None, corner: None, spike: None, pieces: MEDUSA_PIECES },
    Named { name: "butlatlen", crease: Some(80.0), ring: Some(30.0), keep: None, weld: None, corner: None, spike: None, pieces: &[] },
];

/// Whether a model is named in `SMOOTH_MODELS`: as an item on the ground it is a large, rounded
/// thing, unlike the weapons and small items.
pub fn is_named(model: Model) -> bool {
    smoothed_model(model).is_some()
}

/// A location was loaded (depth_calibration.rs): another model may lie where one was.
pub fn new_location() {
    MODELS.with_borrow_mut(|m| m.clear());
    reshape::new_location();
    LOOP_LAYOUTS.with_borrow_mut(|l| l.clear());
}

/// A model named in `SMOOTH_MODELS`: its own settings (the name read once per model and location).
fn smoothed_model(model: Model) -> Option<Named> {
    if let Some(answer) = MODELS.with_borrow(|m| m.get(&place(model)).copied()) {
        return answer;
    }
    let name = model_name(Some(model));
    let answer = SMOOTH_MODELS.iter().find(|x| name.starts_with(x.name)).copied();
    MODELS.with_borrow_mut(|m| m.insert(place(model), answer));
    answer
}

/// The faces of the mesh about to be drawn (`mesh_faces_a`, `mesh_faces_b`), for the shadow map: those
/// `note_part` read, or read here. `eye`: the camera in the mesh's space, a point if `perspective`.
pub fn faces_of(list: MeshFaces, count: u32, eye: [f32; 3], perspective: bool) -> Option<Rc<Vec<Face>>> {
    let noted = NOTED.take().filter(|(at, faces)| *at == place(list) && faces.len() == count as usize);
    noted.map(|(_, faces)| faces).or_else(|| read_faces(list, count, eye, perspective))
}

fn read_faces(list: MeshFaces, count: u32, eye: [f32; 3], perspective: bool) -> Option<Rc<Vec<Face>>> {
    let mut faces = Vec::with_capacity(count as usize);
    for i in 0..count {
        let face = list.face(i);
        let n = crate::render::shadows::map::point_values(face.normal());
        let value = eye[0] * n[0] + eye[1] * n[1] + eye[2] * n[2] + if perspective { face.d().get() } else { 0.0 };
        let mut fc = Face { position: [0; 3], vertex: [0; 3], at: [[0.0; 3]; 3], visible: value <= 0.0, uv: [[0.0; 2]; 3] };
        for k in 0..3 {
            let vertex = face.vertex(k as u32).get_checked()?;
            let p = vertex.position().get_checked()?;
            fc.position[k] = vertex.position_index().get();
            fc.vertex[k] = vertex.index().get();
            fc.uv[k] = [vertex.u().get(), vertex.v().get()];
            fc.at[k] = crate::render::shadows::map::point_values(p);
        }
        faces.push(fc);
    }
    Some(Rc::new(faces))
}

fn read_part(faces: Option<MeshFaces>, count: i32) -> Option<Part> {
    let (Some(list), Some(eye_at)) = (faces, MESH_EYE.get_checked()) else { return None };
    if !(1..=20_000).contains(&count) {
        return None;
    }
    // Which objects are smoothed is decided by `note_part` (`smoothed_object`: heroes, fighters
    // and the named actors: crates, barrels and other scenery are made of
    // flat panels the rounding bends; a list of what to smooth, not of what to leave). What a
    // character carries is drawn as part of it.
    let perspective = MESH_EYE_IS_POINT.get();
    let faces = read_faces(list, count as u32, crate::render::shadows::map::point_values(eye_at), perspective)?;
    let ((a, ta), (b, tb)) = (crate::render::shadows::map::transform_values(VIEW_TRANSFORM), crate::render::shadows::map::transform_values(MESH_TRANSFORM));
    let transform = Transform { a, ta, b, tb };
    Some(Part { list: place(list), faces, transform, perspective, crease: None, ring: None, keep: None, weld: None, corner: None, spike: None, pieces: &[] })
}

/// `--log-smooth`: how finely a new layout is cut (some parts, the feet and
/// limbs, can be far denser than others): its pieces' steps per edge, its bands' steps across and
/// along.
fn log_layout(layout: &Layout) {
    let n = layout.bands.len().max(1) as f64;
    let across: u32 = layout.bands.iter().map(|b| b.steps).sum();
    let rows: u32 = layout.bands.iter().map(|b| b.rows).sum();
    let edges: u32 = layout.piece_steps.iter().flatten().sum();
    let fine = layout.piece_steps.iter().filter(|x| x.iter().all(|&s| s == layout.level)).count();
    eprintln!(
        "gorky17: smooth: layout faces {} pieces {} (steps per edge {:.2} on average, {fine} at the full level {}) bands {} (steps across a half {:.2}, along {:.2} on average)",
        layout.faces,
        layout.pieces.len(),
        edges as f64 / (3 * layout.pieces.len()).max(1) as f64,
        layout.level,
        layout.bands.len(),
        across as f64 / n,
        rows as f64 / n
    );
}

/// At each Direct3D draw (ddraw.rs): the smoothed triangles in place of a mesh part's, or None to
/// draw as given. Only the first draw after a part, from the game's index list, with one triangle
/// per visible face, and a draw straight after it of the same triangles (an effect pass, `Repeat`).
/// `sources`, if wanted, gets each new vertex's `Source` (of a `Mesh`). `for_gpu`: the GPU may do it.
pub fn refine(kind: u32, vertices: &[Vertex], indices: Option<&[u16]>, index_at: u32, sources: Option<&mut Vec<Source>>, for_gpu: bool) -> Option<Smoothed> {
    if !on() {
        return None;
    }
    // The draw's hash only where it is needed: a part's draw (kept for a repeat) and the draw
    // after one (compared), not every other draw.
    let repeat = REPEAT.take();
    let (part, mut draw) = match PART.take() {
        Some(part) => (part, None),
        None => {
            let repeat = repeat?;
            let draw = same_draw(kind, vertices, indices);
            (repeat.draw == draw).then_some(())?;
            (repeat.part, Some(draw))
        }
    };
    // A facing arrow's quad is never a part, though a part noted but not drawn as expected may
    // still be waiting. Dropped here.
    if !crate::state().smooth_models || crate::game::motion::facing_arrows::drawing() {
        return None;
    }
    let ix = indices?;
    let count = |i: usize, n: u64| {
        if crate::state().log_smooth {
            COUNTS.with_borrow_mut(|c| {
                c[i] += n;
                if i < 3 && (c[0] + c[1] + c[2]) % 20_000 == 1 {
                    eprintln!(
                        "gorky17: smooth: parts refined {}, not a part's draw {}, no projection fit {} (drawn uncut at the edge {}); triangles {} -> {}; smoothing {:.1} µs a part refined",
                        c[0],
                        c[1],
                        c[2],
                        c[6],
                        c[3],
                        c[4],
                        c[5] as f64 / 1000.0 / c[0].max(1) as f64
                    );
                }
            });
        }
    };
    if kind != 4 || !is_mesh_index_list(index_at) || ix.iter().any(|&i| i as usize >= vertices.len()) {
        count(1, 1);
        return None;
    }
    // One drawn triangle per visible face, in order; else the game cut the part (`uncut`).
    if !one_per_face(&part.faces, ix, vertex_cache(vertices.len())) {
        count(1, 1);
        return None;
    }
    let faces = &part.faces[..];
    let drawn: Vec<[u16; 3]> = ix.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
    let welded;
    let (faces, vertices) = match part.weld {
        Some(tolerance) => {
            // The label's turn is chosen at the part's first drawing in each placement (barrels
            // sharing a model stand turned their own ways), so it never moves while it stands.
            thread_local! {
                /// Per part (its face list) and placement (its model-to-world turn): the sides its
                /// label is turned by.
                static TURNS: RefCell<QuickMap<(Place, [u32; 9]), usize>> = RefCell::new(QuickMap::default());
            }
            let key = (part.list, part.transform.b.map(f32::to_bits));
            welded = weld_uv(faces, &drawn, vertices, tolerance, |joined| {
                TURNS.with_borrow_mut(|t| {
                    // Kept small should a part move (each placement a new entry).
                    if t.len() >= 256 && !t.contains_key(&key) {
                        t.clear();
                    }
                    *t.entry(key).or_insert_with(|| label_turn(joined))
                })
            });
            (&welded.0[..], &welded.1[..])
        }
        None => (faces, vertices),
    };
    let st = crate::state();
    let settings = Settings { level: st.smooth_level, crease_cos: part.crease.unwrap_or(st.smooth_crease).to_radians().cos(), round: st.smooth_round, corner: st.smooth_corner, band_step: st.smooth_band_step, detail: st.smooth_detail, fill: st.smooth_fill, shading: st.smooth_shading };
    let started = std::time::Instant::now();
    let mesh = |made: Option<(Vec<Vertex>, Vec<u16>)>| made.map(|(v, i)| Smoothed::Mesh(v, i));
    let out = if st.smooth_loop {
        LOOP_LAYOUTS.with_borrow_mut(|layouts| {
            let steps = st.smooth_steps;
            let keep = part.keep.unwrap_or(st.smooth_keep);
            if layouts.get(&part.list).is_none_or(|x| x.layout.steps != steps || !same_faces(&x.layout.ids, faces)) {
                let mut layout = loop_subdivision::build(faces, settings.crease_cos, part.ring, part.corner, part.spike, part.pieces, steps);
                loop_subdivision::follow_texture(&mut layout, faces, keep);
                let on_gpu = DRAWN_PART.get_checked().and_then(skin::Skin::read).and_then(|skin| Some((Rc::new(Fixed::new(&layout)?), skin)));
                layouts.insert(part.list, Subdivided { layout, on_gpu });
            }
            let Subdivided { layout, on_gpu } = &layouts[&part.list];
            if st.study_skeleton {
                loop_subdivision::skeleton_study::compare(&model_name(MODEL.get()), part.list, faces, &drawn, vertices, &part.transform, part.perspective, layout, keep);
            }
            if let Some((fixed, skin)) = on_gpu.as_ref().filter(|_| for_gpu && settings.shading) {
                thread_local! {
                    static POSED: RefCell<Vec<[f32; 3]>> = const { RefCell::new(Vec::new()) };
                }
                return POSED.with_borrow_mut(|posed| {
                    skin.posed(PLAYER.get().and_then(|p| p.pose().get_checked()), posed);
                    let model = loop_subdivision::gpu::smooth_model(faces, &drawn, vertices, &part.transform, part.perspective, layout, fixed, posed, keep)?;
                    Some(Smoothed::Model(Rc::new(model)))
                });
            }
            mesh(loop_subdivision::smooth(faces, &drawn, vertices, &part.transform, part.perspective, layout, settings.shading, keep, sources))
        })
    } else if settings.round > 0.0 {
        // The part's layout, worked out at its first drawing and kept.
        LAYOUTS.with_borrow_mut(|layouts| {
            let level = settings.level.clamp(2, 8);
            let fresh = layouts.get(&part.list).is_none_or(|x| x.level != level || !same_faces(&x.ids, faces));
            if fresh {
                let layout = layout_for_draw(faces, &drawn, vertices, &part.transform, part.perspective, &settings, level);
                if crate::state().log_smooth {
                    log_layout(&layout);
                }
                layouts.insert(part.list, layout);
            }
            mesh(smooth(faces, &drawn, vertices, &part.transform, part.perspective, settings, layouts.get(&part.list), sources))
        })
    } else {
        mesh(smooth(faces, &drawn, vertices, &part.transform, part.perspective, settings, None, sources))
    };
    let Some(out) = out else {
        count(2, 1);
        return None;
    };
    count(3, drawn.len() as u64);
    count(4, match &out {
        Smoothed::Mesh(_, i) => i.len() / 3,
        Smoothed::Model(m) => m.faces.len() * m.fixed.triangles.len(),
    } as u64);
    count(5, started.elapsed().as_nanos() as u64);
    count(0, 1);
    let draw = *draw.get_or_insert_with(|| same_draw(kind, vertices, indices));
    REPEAT.set(Some(Repeat { part, draw }));
    Some(out)
}

/// The part with texture corners that nearly agree joined where faces meet (`tolerance` in each
/// coordinate; a model named in `SMOOTH_MODELS`): every corner on one position whose model
/// coordinates lie that close to the first of a group takes the group's average, so a curved
/// surface's texture has no jumps across the old edges. Real seams (another part of the texture)
/// stay, but a prism's label is turned by whole sides so that they lie on the outline
/// (`turn_label` by `turn`'s answer for the joined faces). The faces get the new model coordinates
/// (for the faces drawn though culled), and so do the draw's corners where the game draws the
/// model's own; other coordinates (an effect pass) are not turned, each corner taking the same
/// point of its face: the joined corner's weights in the face's model coordinates.
fn weld_uv(faces: &[Face], drawn: &[[u16; 3]], vertices: &[Vertex], tolerance: f32, turn: impl FnOnce(&[Face]) -> usize) -> (Vec<Face>, Vec<Vertex>) {
    // Per position its groups: the first member's coordinates, the sum, the count.
    let mut groups: QuickMap<u32, Vec<([f32; 2], [f32; 2], f32)>> = QuickMap::default();
    let mut member = vec![[0usize; 3]; faces.len()];
    for (f, face) in faces.iter().enumerate() {
        for k in 0..3 {
            let uv = face.uv[k];
            let list = groups.entry(face.position[k]).or_default();
            let at = list.iter().position(|g| (g.0[0] - uv[0]).abs() <= tolerance && (g.0[1] - uv[1]).abs() <= tolerance).unwrap_or_else(|| {
                list.push((uv, [0.0; 2], 0.0));
                list.len() - 1
            });
            let g = &mut list[at];
            g.1 = [g.1[0] + uv[0], g.1[1] + uv[1]];
            g.2 += 1.0;
            member[f][k] = at;
        }
    }
    let mut out = faces.to_vec();
    for (face, m) in out.iter_mut().zip(&member) {
        for k in 0..3 {
            let g = groups[&face.position[k]][m[k]];
            face.uv[k] = [g.1[0] / g.2, g.1[1] / g.2];
        }
    }
    let turn = turn(&out);
    let turned = (turn != 0).then(|| turn_label(&out, turn)).flatten();
    let mut corners = vertices.to_vec();
    let visible = faces.iter().enumerate().filter(|f| f.1.visible).map(|f| f.0);
    for (t, f) in drawn.iter().zip(visible) {
        let own = (0..3).all(|k| {
            let v = &vertices[t[k] as usize];
            (v.u - faces[f].uv[k][0]).abs() < 1e-4 && (v.v - faces[f].uv[k][1]).abs() < 1e-4
        });
        if let (true, Some(turned)) = (own, &turned) {
            for k in 0..3 {
                let v = &mut corners[t[k] as usize];
                [v.u, v.v] = turned[f].uv[k];
            }
            continue;
        }
        let [a, b, c] = faces[f].uv;
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-9 {
            continue;
        }
        for k in 0..3 {
            // The joined corner's weights in the face's own coordinates.
            let p = out[f].uv[k];
            let w1 = ((p[0] - a[0]) * (c[1] - a[1]) - (p[1] - a[1]) * (c[0] - a[0])) / area;
            let w2 = ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) / area;
            let w = [1.0 - w1 - w2, w1, w2];
            let v = &mut corners[t[k] as usize];
            v.u = (0..3).map(|j| vertices[t[j] as usize].u * w[j]).sum();
            v.v = (0..3).map(|j| vertices[t[j] as usize].v * w[j]).sum();
        }
    }
    (turned.unwrap_or(out), corners)
}

/// A prism standing on y (the barrel): its side count `n`, its axis (centre) and side 0's angle
/// around it, and each position's side (side i at that angle plus i/n of a turn) and end (0
/// bottom, 1 top); None for another shape.
struct Prism {
    n: usize,
    centre: [f32; 3],
    base: f32,
    sides: QuickMap<u32, (usize, usize)>,
}

fn prism_sides(faces: &[Face]) -> Option<Prism> {
    let mut at: QuickMap<u32, [f32; 3]> = QuickMap::default();
    for face in faces {
        for k in 0..3 {
            at.insert(face.position[k], face.at[k]);
        }
    }
    let n = at.len() / 2;
    if n < 3 || at.len() != 2 * n {
        return None;
    }
    let count = at.len() as f32;
    let centre = at.values().fold([0.0f32; 3], |s, p| add(s, scale(*p, 1.0 / count)));
    let angle = |p: [f32; 3]| (p[2] - centre[2]).atan2(p[0] - centre[0]);
    let first = angle(*at.values().next()?);
    let step = std::f32::consts::TAU / n as f32;
    let mut sides = QuickMap::default();
    let mut seen = vec![[false; 2]; n];
    for (&position, &p) in &at {
        let x = (angle(p) - first).rem_euclid(std::f32::consts::TAU) / step;
        let side = x.round() as usize % n;
        let end = (p[1] > centre[1]) as usize;
        if (x - x.round()).abs() > 0.05 || std::mem::replace(&mut seen[side][end], true) {
            return None;
        }
        sides.insert(position, (side, end));
    }
    Some(Prism { n, centre, base: first, sides })
}

/// How many sides to turn a prism's label by so that its seams (the side edges where the
/// faces' coordinates differ) lie nearest the outline as the camera sees the part, its drawn
/// faces being the half toward the camera; 0 for another shape or no seam.
/// The barrel's two strips of texture meet on opposite edges, the one seen as a break down its
/// side.
fn label_turn(faces: &[Face]) -> usize {
    let Some(Prism { n, centre, base, sides }) = prism_sides(faces) else { return 0 };
    let is_side = |f: &Face| f.at.iter().any(|p| p[1] != f.at[0][1]);
    let mut uvs: QuickMap<u32, Vec<[f32; 2]>> = QuickMap::default();
    for face in faces.iter().filter(|f| is_side(f)) {
        for k in 0..3 {
            let list = uvs.entry(face.position[k]).or_default();
            if !list.contains(&face.uv[k]) {
                list.push(face.uv[k]);
            }
        }
    }
    let mut seams: Vec<usize> = uvs.iter().filter(|x| x.1.len() > 1).map(|x| sides[x.0].0).collect();
    seams.sort_unstable();
    seams.dedup();
    // Toward the camera: from the axis to the middle of the drawn sides.
    let drawn: Vec<&Face> = faces.iter().filter(|f| f.visible && is_side(f)).collect();
    if seams.is_empty() || drawn.is_empty() {
        return 0;
    }
    let toward = drawn.iter().fold([0.0f32; 3], |s, f| add(s, sub(scale(add(add(f.at[0], f.at[1]), f.at[2]), 1.0 / 3.0), centre)));
    let camera = toward[2].atan2(toward[0]);
    let step = std::f32::consts::TAU / n as f32;
    // The seam nearest the camera as far from it as can be: one seam goes to the back, two opposite
    // ones (the barrel's) onto the outline, across the view.
    let cost = |turn: usize| seams.iter().map(|&s| (base + ((s + turn) % n) as f32 * step - camera).cos()).fold(f32::MIN, f32::max);
    (0..n).min_by(|&a, &b| cost(a).total_cmp(&cost(b))).unwrap_or(0)
}

/// The prism's label turned by `turn` sides: each side face takes the coordinates of the face
/// `turn` sides back (the sides split alike), each end face those of the position `turn` sides
/// back (an end's coordinates are one per position, however it is split). None if a face has
/// no counterpart.
fn turn_label(faces: &[Face], turn: usize) -> Option<Vec<Face>> {
    let Prism { n, sides, .. } = prism_sides(faces)?;
    let back = |p: u32| -> (usize, usize) {
        let (side, end) = sides[&p];
        ((side + n - turn % n) % n, end)
    };
    let mut side_faces: QuickMap<[(usize, usize); 3], usize> = QuickMap::default();
    let mut end_uv: QuickMap<(usize, usize), [f32; 2]> = QuickMap::default();
    for (f, face) in faces.iter().enumerate() {
        let mut key = face.position.map(|p| sides[&p]);
        if key.iter().all(|x| x.1 == key[0].1) {
            for k in 0..3 {
                end_uv.insert(key[k], face.uv[k]);
            }
        } else {
            key.sort_unstable();
            side_faces.insert(key, f);
        }
    }
    let mut out = faces.to_vec();
    for face in &mut out {
        let from = face.position.map(back);
        if from.iter().all(|x| x.1 == from[0].1) {
            for k in 0..3 {
                face.uv[k] = *end_uv.get(&from[k])?;
            }
        } else {
            let mut key = from;
            key.sort_unstable();
            let source = &faces[*side_faces.get(&key)?];
            for k in 0..3 {
                let j = (0..3).find(|&j| sides[&source.position[j]] == from[k])?;
                face.uv[k] = source.uv[j];
            }
        }
    }
    Some(out)
}

/// What tells a draw of the same triangles at the same places: a hash of its kind, its indices and
/// its vertices' screen positions (not their colours or texture coordinates, which an effect
/// pass changes).
fn same_draw(kind: u32, vertices: &[Vertex], indices: Option<&[u16]>) -> u64 {
    // Four at a time: one after another each multiplication waits for the one before.
    let mut lanes = [0xcbf2_9ce4_8422_2325_u64 ^ kind as u64, 1, 2, 3];
    let mut add = |words: [u32; 4]| lanes = std::array::from_fn(|i| (lanes[i] ^ words[i] as u64).wrapping_mul(0x0100_0000_01b3));
    let (fours, rest) = indices.unwrap_or_default().as_chunks::<4>();
    fours.iter().for_each(|i| add(i.map(u32::from)));
    rest.iter().for_each(|&i| add([i as u32, u32::MAX, 0, 0]));
    vertices.iter().for_each(|v| add([v.x, v.y, v.z, v.rhw].map(f32::to_bits)));
    lanes.iter().fold(0, |hash, lane| (hash ^ lane).wrapping_mul(0x0100_0000_01b3).rotate_left(23))
}

/// The game's vertex cache of the draw in progress (filled by the mesh routines' vertex
/// callback during their draw): where the draw put vertex `v` (a corner's vertex index), an
/// index among its `vertex_count` vertices, or None if it has not drawn it.
pub(crate) fn vertex_cache(vertex_count: usize) -> impl Fn(u32) -> Option<u16> {
    let stamp = DRAW_NUMBER.get();
    move |v: u32| {
        if v > VERTEX_CACHE_SIZE {
            return None;
        }
        let entry = VERTEX_CACHE.entry(v);
        if entry.stamp().get() != stamp {
            return None;
        }
        let i = entry.index().get();
        ((i as usize) < vertex_count).then_some(i as u16)
    }
}

/// Whether the draw's triangles `ix` are the visible faces, one each and in face order, each with
/// the corners the vertex cache gives its face: then drawn triangle t is visible face t. The count
/// alone does not tell: a part the game cut at the screen's edge can draw exactly as many triangles
/// as it has visible faces (faces wholly outside left out, as many added by fans across the edge).
fn one_per_face(faces: &[Face], ix: &[u16], drawn_at: impl Fn(u32) -> Option<u16>) -> bool {
    let visible = faces.iter().filter(|f| f.visible);
    ix.len() == 3 * visible.clone().count() && visible.zip(ix.chunks_exact(3)).all(|(f, t)| (0..3).all(|k| drawn_at(f.vertex[k]) == Some(t[k])))
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Each edge cut into this many pieces (1: no change).
    pub level: u32,
    /// Neighbouring faces whose normals' cosine is below this meet at a crease.
    pub crease_cos: f32,
    /// Creases rounded off over this share of their faces (`refine_mesh`; 0: kept sharp).
    pub round: f32,
    /// Corners pushed in by this times the edges' rule.
    pub corner: f32,
    /// Each band cut across into steps turning by at most this many degrees each (at least one
    /// and at most `level` per half; 0: always `level`).
    pub band_step: f32,
    /// Each edge of a rounded layout cut into steps about this many game pixels long, from its
    /// length when the part is first drawn (at least one, at most `level`; 0: always `level`).
    pub detail: f32,
    /// How close a band passes to its sharp edge: 0, a quadratic from one face's inner line aimed
    /// at the edge to the other's (it cuts in, the shape loses volume); 1, through the edge itself
    /// (then the corners stay put, their fans with a few zero-area triangles).
    pub fill: f32,
    /// Smooth shading (else boxes such as boots are shaded face by face): the game's vertex colours averaged
    /// over each corner's smooth faces, and across each rounded edge's band toward the average of
    /// both its faces at the edge (`Shade`; off with `--no-smooth-shading`).
    pub shading: bool,
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn normalize(a: [f32; 3]) -> Option<[f32; 3]> {
    let l = dot(a, a).sqrt();
    (l > 1e-12).then(|| scale(a, 1.0 / l))
}

/// acos to within 0.0001 radians (Abramowitz and Stegun 4.4.45), several times cheaper than the
/// library's: the per-frame normal weights (`evaluate`) don't need more.
fn fast_acos(x: f32) -> f32 {
    let a = x.abs().min(1.0);
    let r = (1.0 - a).sqrt() * (1.570_728_8 + a * (-0.212_114_4 + a * (0.074_261_0 + a * -0.018_729_3)));
    if x < 0.0 { std::f32::consts::PI - r } else { r }
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// Per face: its corners' normals and which of its edges (k: corner k to corner k + 1) are creases.
pub fn corner_normals(faces: &[Face], crease_cos: f32) -> (Vec<[[f32; 3]; 3]>, Vec<[bool; 3]>) {
    let normals: Vec<Option<[f32; 3]>> = faces.iter().map(face_normal).collect();
    corner_normals_with(faces, crease_cos, &normals)
}

fn face_normal(f: &Face) -> Option<[f32; 3]> {
    normalize(cross(sub(f.at[1], f.at[0]), sub(f.at[2], f.at[0])))
}

/// As `corner_normals`, with each face's normal given (a rounded mesh's pieces take their original
/// face's, so the line where a band meets a flat side keeps the side's normal and the side stays
/// flat).
pub fn corner_normals_with(faces: &[Face], crease_cos: f32, normals: &[Option<[f32; 3]>]) -> (Vec<[[f32; 3]; 3]>, Vec<[bool; 3]>) {
    // Edge (lower, higher position index) -> (face, edge k).
    let mut edges: QuickMap<(u32, u32), Vec<(usize, usize)>> = QuickMap::default();
    for (i, f) in faces.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (f.position[k], f.position[(k + 1) % 3]);
            if a != b {
                edges.entry((a.min(b), a.max(b))).or_default().push((i, k));
            }
        }
    }
    let mut crease = vec![[true; 3]; faces.len()];
    let mut parent: Vec<usize> = (0..3 * faces.len()).collect();
    let corner_at = |face: usize, position: u32| -> Option<usize> { (0..3).find(|&k| faces[face].position[k] == position).map(|k| 3 * face + k) };
    for (&(a, b), list) in &edges {
        let &[(f, kf), (g, kg)] = list.as_slice() else { continue };
        let (Some(nf), Some(ng)) = (normals[f], normals[g]) else { continue };
        if dot(nf, ng) < crease_cos {
            continue;
        }
        crease[f][kf] = false;
        crease[g][kg] = false;
        for p in [a, b] {
            if let (Some(x), Some(y)) = (corner_at(f, p), corner_at(g, p)) {
                let (rx, ry) = (find(&mut parent, x), find(&mut parent, y));
                parent[rx] = ry;
            }
        }
    }
    // Each group's normal: its faces' normals weighted by the corner's angle.
    let mut sums = vec![[0.0f32; 3]; 3 * faces.len()];
    for (i, f) in faces.iter().enumerate() {
        let Some(n) = normals[i] else { continue };
        for k in 0..3 {
            let (e1, e2) = (sub(f.at[(k + 1) % 3], f.at[k]), sub(f.at[(k + 2) % 3], f.at[k]));
            let angle = match (normalize(e1), normalize(e2)) {
                (Some(u), Some(v)) => dot(u, v).clamp(-1.0, 1.0).acos(),
                _ => 0.0,
            };
            let r = find(&mut parent, 3 * i + k);
            sums[r] = add(sums[r], scale(n, angle));
        }
    }
    let mut out = vec![[[0.0; 3]; 3]; faces.len()];
    for (i, o) in out.iter_mut().enumerate() {
        for k in 0..3 {
            let r = find(&mut parent, 3 * i + k);
            o[k] = normalize(sums[r]).or(normals[i]).unwrap_or([0.0, 0.0, 1.0]);
        }
    }
    (out, crease)
}

/// The PN triangle's control point near `p` on the edge to `q` (`n`: p's normal); straight on a
/// crease.
fn edge_control(p: [f32; 3], q: [f32; 3], n: [f32; 3], crease: bool) -> [f32; 3] {
    let w = if crease { 0.0 } else { dot(sub(q, p), n) };
    scale(sub(add(scale(p, 2.0), q), scale(n, w)), 1.0 / 3.0)
}

/// The patch of one face: corners, normals, crease edges.
struct Patch {
    p: [[f32; 3]; 3],
    position: [u32; 3],
    /// b[k][0]: the control point near corner k toward corner k + 1; b[k][1]: near corner k + 1
    /// toward corner k (edge k).
    b: [[[f32; 3]; 2]; 3],
    centre: [f32; 3],
}

impl Patch {
    fn new(face: &Face, n: &[[f32; 3]; 3], crease: &[bool; 3]) -> Patch {
        let p = face.at;
        let b: [[[f32; 3]; 2]; 3] = std::array::from_fn(|k| {
            let j = (k + 1) % 3;
            [edge_control(p[k], p[j], n[k], crease[k]), edge_control(p[j], p[k], n[j], crease[k])]
        });
        let e = scale(b.iter().flatten().fold([0.0; 3], |s, &x| add(s, x)), 1.0 / 6.0);
        let v = scale(add(add(p[0], p[1]), p[2]), 1.0 / 3.0);
        let centre = add(e, scale(sub(e, v), 0.5));
        Patch { p, position: face.position, b, centre }
    }

    /// The point on edge k at step `s` of `level` from corner k, worked out from the corner with
    /// the lower position index, so the face across the edge gets the same bits.
    fn edge_point(&self, k: usize, s: u32, level: u32) -> [f32; 3] {
        let j = (k + 1) % 3;
        let (p0, c0, c1, p1, s) = if self.position[k] <= self.position[j] {
            (self.p[k], self.b[k][0], self.b[k][1], self.p[j], s)
        } else {
            (self.p[j], self.b[k][1], self.b[k][0], self.p[k], level - s)
        };
        cubic(p0, c0, c1, p1, s, level)
    }

    /// The point at barycentric weights (w0, w1, w2) = (l0, l1, l2) / level.
    fn point(&self, l: [u32; 3], level: u32) -> [f32; 3] {
        for k in 0..3 {
            if l[k] == level {
                return self.p[k];
            }
        }
        // On an edge: the weight of the corner opposite it is 0.
        for k in 0..3 {
            let (j, o) = ((k + 1) % 3, (k + 2) % 3);
            if l[o] == 0 {
                return self.edge_point(k, l[j], level);
            }
        }
        let w = l.map(|x| x as f32 / level as f32);
        let mut r = [0.0; 3];
        for k in 0..3 {
            let j = (k + 1) % 3;
            r = add(r, scale(self.p[k], w[k] * w[k] * w[k]));
            r = add(r, scale(self.b[k][0], 3.0 * w[k] * w[k] * w[j]));
            r = add(r, scale(self.b[k][1], 3.0 * w[k] * w[j] * w[j]));
        }
        add(r, scale(self.centre, 6.0 * w[0] * w[1] * w[2]))
    }
}

/// The draw's projection from camera space to its vertices, fitted per coordinate.
#[derive(Clone, Copy, Debug)]
pub struct Projection {
    perspective: bool,
    x: (f64, f64),
    y: (f64, f64),
    z: (f64, f64),
    rhw: (f64, f64),
}

fn fit(pairs: &[(f64, f64)]) -> (f64, f64) {
    let n = pairs.len() as f64;
    let (mx, my) = pairs.iter().fold((0.0, 0.0), |(a, b), &(x, y)| (a + x / n, b + y / n));
    let (sxx, sxy) = pairs.iter().fold((0.0, 0.0), |(a, b), &(x, y)| (a + (x - mx) * (x - mx), b + (x - mx) * (y - my)));
    let slope = if sxx > 1e-18 { sxy / sxx } else { 0.0 };
    (slope, my - slope * mx)
}

impl Projection {
    /// As models.metal takes it: slope and offset of x, y, z and 1/w; and whether the camera is a
    /// perspective one.
    pub fn numbers(&self) -> ([f32; 8], bool) {
        let [x, y, z, w] = [self.x, self.y, self.z, self.rhw].map(|(slope, offset)| [slope as f32, offset as f32]);
        ([x[0], x[1], y[0], y[1], z[0], z[1], w[0], w[1]], self.perspective)
    }

    /// Fitted to (camera, vertex) pairs; None if any vertex is missed by more than about a
    /// hundredth of a pixel (or the depths by more than 1e-5).
    pub fn fit(pairs: &[([f32; 3], Vertex)], perspective: bool) -> Option<Projection> {
        if pairs.len() < 3 {
            return None;
        }
        let input = |c: [f32; 3]| -> Option<(f64, f64)> {
            if perspective {
                let z = c[2] as f64;
                (z.abs() > 1e-9).then(|| (c[0] as f64 / z, c[1] as f64 / z))
            } else {
                Some((c[0] as f64, c[1] as f64))
            }
        };
        let mut xs = Vec::with_capacity(pairs.len());
        let mut ys = Vec::with_capacity(pairs.len());
        let mut zs = Vec::with_capacity(pairs.len());
        let mut ws = Vec::with_capacity(pairs.len());
        for (c, v) in pairs {
            let (x, y) = input(*c)?;
            xs.push((x, v.x as f64));
            ys.push((y, v.y as f64));
            zs.push((c[2] as f64, v.z as f64));
            if v.z.abs() < 1e-12 {
                return None;
            }
            ws.push((1.0 / v.z as f64, v.rhw as f64));
        }
        let p = Projection { perspective, x: fit(&xs), y: fit(&ys), z: fit(&zs), rhw: fit(&ws) };
        for (c, v) in pairs {
            let q = p.apply(*c)?;
            let bad = (q.x - v.x).abs() > 0.02 || (q.y - v.y).abs() > 0.02 || (q.z - v.z).abs() > 1e-5 || (q.rhw - v.rhw).abs() > 1e-4 * v.rhw.abs().max(1e-6);
            if bad {
                return None;
            }
        }
        Some(p)
    }

    /// Whether it misses none of the pairs by more than `share` of what `fit` allows.
    fn holds(&self, pairs: &[([f32; 3], Vertex)], share: f32) -> bool {
        let one = |(slope, offset): (f64, f64)| (slope as f32, offset as f32);
        let (x, y, z, rhw) = (one(self.x), one(self.y), one(self.z), one(self.rhw));
        pairs.iter().fold(pairs.len() >= 3, |fine, (c, v)| {
            let near = if self.perspective { 1.0 / c[2] } else { 1.0 };
            let depth = z.0 * c[2] + z.1;
            fine & ((x.0 * (c[0] * near) + x.1 - v.x).abs() <= 0.02 * share)
                & ((y.0 * (c[1] * near) + y.1 - v.y).abs() <= 0.02 * share)
                & ((depth - v.z).abs() <= 1e-5 * share)
                & ((rhw.0 / depth + rhw.1 - v.rhw).abs() <= 1e-4 * share * v.rhw.abs().max(1e-6))
        })
    }

    fn apply(&self, c: [f32; 3]) -> Option<Vertex> {
        let [x, y, z, rhw] = self.point(c)?;
        Some(Vertex { x, y, z, rhw, diffuse: 0, specular: 0, u: 0.0, v: 0.0 })
    }

    /// Points before the camera's `shift`, each onto the screen in its place: x, y, z, rhw. None if one
    /// has no place there.
    fn points(&self, points: &mut [[f32; 4]], shift: [f32; 3]) -> Option<()> {
        let one = |(slope, offset): (f64, f64)| (slope as f32, offset as f32);
        let (x, y, z, rhw) = (one(self.x), one(self.y), one(self.z), one(self.rhw));
        let mut fine = true;
        for p in points {
            let c = [p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]];
            let near = if self.perspective { 1.0 / c[2] } else { 1.0 };
            let depth = z.0 * c[2] + z.1;
            fine &= (near.abs() <= 1e9) & (depth.abs() >= 1e-12);
            *p = [x.0 * (c[0] * near) + x.1, y.0 * (c[1] * near) + y.1, depth, rhw.0 / depth + rhw.1];
        }
        fine.then_some(())
    }

    /// A camera point on the screen: x, y, z, rhw.
    #[inline(always)]
    fn point(&self, c: [f32; 3]) -> Option<[f32; 4]> {
        let c = c.map(|v| v as f64);
        let near = if self.perspective {
            if c[2].abs() < 1e-9 {
                return None;
            }
            1.0 / c[2]
        } else {
            1.0
        };
        let z = self.z.0 * c[2] + self.z.1;
        if z.abs() < 1e-12 {
            return None;
        }
        Some([(self.x.0 * (c[0] * near) + self.x.1) as f32, (self.y.0 * (c[1] * near) + self.y.1) as f32, z as f32, (self.rhw.0 / z + self.rhw.1) as f32])
    }
}

/// A colour's four bytes blended by the weights.
fn blend_colour(c: [u32; 3], w: [f32; 3]) -> u32 {
    let mut out = 0u32;
    for shift in [0, 8, 16, 24] {
        let v: f32 = (0..3).map(|k| ((c[k] >> shift) & 0xff) as f32 * w[k]).sum();
        out |= (v.round().clamp(0.0, 255.0) as u32) << shift;
    }
    out
}

/// The mesh with its sharp edges rounded off (`Settings::round` > 0): the pieces `smooth` curves,
/// and the bands and corners it draws as they are.
pub struct Refined {
    pub faces: Vec<Face>,
    /// Per refined face: the original face it lies in, and its corners' barycentric weights there
    /// (for colours and texture coordinates).
    pub parent: Vec<usize>,
    pub weights: Vec<[[f32; 3]; 3]>,
    /// Per original face, triangles drawn as they are (its halves of the bands along sharp edges,
    /// its corners' fans), sharing their vertices: (place, weights in the face) and corner indices
    /// (counted from the face's first extra vertex). Kept flat, one list for every face, so a
    /// frame makes a few lists instead of two per face: `extra_at[face]` is the face's ranges
    /// (vertices from, to; triangles from, to); empty when nothing is rounded.
    pub extra_v: Vec<([f32; 3], [f32; 3])>,
    pub extra_t: Vec<[u32; 3]>,
    pub extra_at: Vec<[u32; 4]>,
}

impl Refined {
    fn identity(faces: &[Face]) -> Refined {
        let id = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        Refined { faces: faces.to_vec(), parent: (0..faces.len()).collect(), weights: vec![id; faces.len()], extra_v: Vec::new(), extra_t: Vec::new(), extra_at: Vec::new() }
    }
}

/// A point of a refined face: (position id, place, weights in the original face).
type Point = (u32, [f32; 3], [f32; 3]);

/// The cubic from p0 (control c0) to p1 (control c1) at step s of `level`.
fn cubic(p0: [f32; 3], c0: [f32; 3], c1: [f32; 3], p1: [f32; 3], s: u32, level: u32) -> [f32; 3] {
    let t = s as f32 / level as f32;
    let u = 1.0 - t;
    add(add(scale(p0, u * u * u), scale(c0, 3.0 * u * u * t)), add(scale(c1, 3.0 * u * t * t), scale(p1, t * t * t)))
}

/// A straight edge's point at step s of `level` from `p`, bit for bit as a patch samples that edge
/// (`Patch::edge_point` with straight controls, from the lower position id).
fn straight_point(p: &Point, q: &Point, s: u32, level: u32) -> [f32; 3] {
    let (a, b, s) = if p.0 <= q.0 { (p, q, s) } else { (q, p, level - s) };
    cubic(a.1, edge_control(a.1, b.1, [0.0; 3], true), edge_control(b.1, a.1, [0.0; 3], true), b.1, s, level)
}

fn mix3(a: [f32; 3], b: [f32; 3], s: f32) -> [f32; 3] {
    add(a, scale(sub(b, a), s))
}

/// How a point of the rounded mesh is placed from the part's faces, each frame.
#[derive(Clone, Copy, Debug)]
enum Recipe {
    /// A face's corner k as it is.
    Corner(u32, u8),
    /// On a face's edge from corner `near` toward corner `far`, `round` of the way.
    Split(u32, u8, u8),
    /// A face's corner k, `round` in from both its edges.
    Inset(u32, u8),
    /// A face's corner k (a sharp edge's point) moved in by `Layout::moves[i]`.
    Moved(u32, u8, u32),
}

/// A band along a sharp edge: its faces (lower first), and its ends' points (point indices) on
/// each face's inner line and on the edge itself.
#[derive(Clone, Copy, Debug)]
struct BandRecipe {
    /// Steps across each half (1 to the level): from the edge's bend (`Settings::band_step`).
    steps: u32,
    /// Steps along it (1 to the level): from its length (`Settings::detail`); its faces' pieces
    /// cut its inner lines the same.
    rows: u32,
    inner_f: [u32; 2],
    inner_g: [u32; 2],
    edge: [u32; 2],
}

/// Triangles a face draws as they are.
#[derive(Clone, Copy, Debug)]
enum ExtraRecipe {
    /// Its half of a band: its corners at the band's ends, and its inner line's ends' weights.
    Half { band: u32, lower: bool, ka: u8, kb: u8, wa: [f32; 3], wb: [f32; 3] },
    /// The fan from a moved corner (its corner k) to a band's end curve (end 0 or 1), its half.
    BandFan { centre: u32, k: u8, band: u32, end: u8, lower: bool, line_w: [f32; 3] },
    /// The fan from a moved corner to a cut corner's straight line, point a to point b.
    CutFan { centre: u32, k: u8, a: u32, b: u32, wa: [f32; 3], wb: [f32; 3], steps: u32 },
}

/// A mesh part's rounded layout, worked out once (its faces never change, only their positions;
/// which edges are sharp is decided from the first pose seen, so edges at bending joints don't
/// switch between sharp and smooth): the points and how each is placed, the curved pieces, which
/// of their corners share a normal, the bands and fans.
pub struct Layout {
    /// Which part: its face count and a hash of its faces' position indices.
    faces: usize,
    ids: Vec<[u32; 3]>,
    round: f32,
    level: u32,
    /// `Settings::fill`.
    fill: f32,
    points: Vec<Recipe>,
    /// Per moved point: the bands whose middles' ends it averages (band, end), and the factor.
    moves: Vec<(Vec<(u32, u8)>, f32)>,
    /// The curved pieces: original face, points, corner weights in the original face.
    pieces: Vec<(usize, [u32; 3], [[f32; 3]; 3])>,
    /// Per piece edge (k: from its corner k to k + 1): the steps it is cut into, the same for
    /// every triangle sharing it (`Settings::detail`).
    piece_steps: Vec<[u32; 3]>,
    /// Per piece corner: its normal's group; per piece edge: no neighbouring piece (straight).
    group: Vec<[u32; 3]>,
    groups: usize,
    /// How many extra vertices and triangles a frame makes with every face visible (capacity).
    extra_v: usize,
    extra_t: usize,
    crease: Vec<[bool; 3]>,
    bands: Vec<BandRecipe>,
    extras: Vec<Vec<ExtraRecipe>>,
    /// For the shading (`Shade`).
    shade: ShadeLayout,
}

/// What the shading (`Shade`) needs of a part: per original face corner, its smooth group (faces
/// joined across manifold edges that are not sharp) and its position's number; per face edge,
/// sharp (rounded along a band of `round`; 0: no bands).
pub struct ShadeLayout {
    group: Vec<[u32; 3]>,
    groups: usize,
    pos: Vec<[u32; 3]>,
    positions: usize,
    /// Per smooth group its position's number: a group is the corners at one position.
    group_pos: Vec<u32>,
    sharp: Vec<[bool; 3]>,
    round: f32,
}

/// The shading's groups for `faces`: corners joined across every edge between exactly two faces
/// that `is_sharp` (by its two position indices, lower first) does not call sharp; `sharp`: per face edge.
pub fn shade_layout(faces: &[Face], is_sharp: &dyn Fn((u32, u32)) -> bool, sharp: Vec<[bool; 3]>, round: f32) -> ShadeLayout {
    let mut edges: QuickMap<(u32, u32), Vec<usize>> = QuickMap::default();
    for (i, f) in faces.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (f.position[k], f.position[(k + 1) % 3]);
            if a != b {
                edges.entry((a.min(b), a.max(b))).or_default().push(i);
            }
        }
    }
    let corner_of = |f: usize, p: u32| -> usize { (0..3).find(|&k| faces[f].position[k] == p).expect("corner") };
    let mut parent: Vec<usize> = (0..3 * faces.len()).collect();
    for (&(a, b), list) in &edges {
        let &[f, g] = list.as_slice() else { continue };
        if is_sharp((a, b)) {
            continue;
        }
        for p in [a, b] {
            let (x, y) = (find(&mut parent, 3 * f + corner_of(f, p)), find(&mut parent, 3 * g + corner_of(g, p)));
            parent[x] = y;
        }
    }
    let mut number: QuickMap<usize, u32> = QuickMap::default();
    let group: Vec<[u32; 3]> = (0..faces.len())
        .map(|f| {
            std::array::from_fn(|k| {
                let r = find(&mut parent, 3 * f + k);
                let n = number.len() as u32;
                *number.entry(r).or_insert(n)
            })
        })
        .collect();
    let mut pnumber: QuickMap<u32, u32> = QuickMap::default();
    let pos: Vec<[u32; 3]> = faces
        .iter()
        .map(|f| {
            f.position.map(|p| {
                let n = pnumber.len() as u32;
                *pnumber.entry(p).or_insert(n)
            })
        })
        .collect();
    let mut group_pos = vec![0; number.len()];
    for (g, p) in group.iter().flatten().zip(pos.iter().flatten()) {
        group_pos[*g as usize] = *p;
    }
    ShadeLayout { group, groups: number.len(), pos, positions: pnumber.len(), group_pos, sharp, round }
}

/// Whether the faces are those a layout was made for: the same position indices (`ids`).
fn same_faces(ids: &[[u32; 3]], faces: &[Face]) -> bool {
    ids.len() == faces.len() && ids.iter().zip(faces).all(|(i, f)| *i == f.position)
}

/// Rounds the sharp edges off (sharp edges smoothed only over the
/// edge, corners kept but slightly softened). A manifold edge bending by more than the crease
/// angle becomes a narrow band:
/// - inside each of its two faces, a line parallel to it `round` of the way to the opposite corner
///   (where two sharp edges of a face meet, the lines meet inside it); faces that only touch a
///   sharp edge at a corner get that corner cut off `round` along their edges. A point on an edge
///   is one point of the layout, shared by the faces on both sides;
/// - the band across: the quadratic Bézier from one face's line through the sharp edge itself to
///   the other face's line: it leaves both faces flat, cuts the edge (a quarter of each side's
///   width in from it, at 90°) and fills an inward edge the same way. Each face draws its half;
///   the band is worked out once, so both halves meet bit for bit;
/// - around each point of the sharp edges, a fan from the point, moved in by the average of where
///   its bands' middle lines end (times `corner` where three or more sharp edges meet: corners
///   stay corners, a little softened; not moved at a part's border or where only one sharp edge
///   ends), to the bands' end curves and the cut corners.
/// The rest of each face (inside the lines) is curved by `smooth` as before; the band lines and cuts
/// border only one curved piece, so they stay straight there, sampled as the bands are.
/// `screen`: a model-space point's place on the screen in game pixels (the draw's projection),
/// for the edges' steps; None: every edge `level` steps.
pub fn build_layout(faces: &[Face], settings: &Settings, level: u32, screen: Option<&dyn Fn([f32; 3]) -> Option<[f32; 2]>>) -> Layout {
    let (crease_cos, corner) = (settings.crease_cos, settings.corner);
    let t = settings.round.clamp(0.0, 0.33);
    let normals: Vec<Option<[f32; 3]>> = faces.iter().map(face_normal).collect();
    let mut edges: QuickMap<(u32, u32), Vec<(usize, usize)>> = QuickMap::default();
    for (i, f) in faces.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (f.position[k], f.position[(k + 1) % 3]);
            if a != b {
                edges.entry((a.min(b), a.max(b))).or_default().push((i, k));
            }
        }
    }
    let key = |f: &Face, k: usize| -> (u32, u32) {
        let (a, b) = (f.position[k], f.position[(k + 1) % 3]);
        (a.min(b), a.max(b))
    };
    // The sharp edges (their two faces, lower first; in a fixed order), the sharp edges per
    // position, the borders.
    let mut sharp_list: Vec<((u32, u32), usize, usize)> = Vec::new();
    let mut count: QuickMap<u32, u32> = QuickMap::default();
    let mut border: QuickMap<u32, ()> = QuickMap::default();
    for (&(a, b), list) in &edges {
        let &[(f, _), (g, _)] = list.as_slice() else {
            border.insert(a, ());
            border.insert(b, ());
            continue;
        };
        let (Some(nf), Some(ng)) = (normals[f], normals[g]) else { continue };
        if dot(nf, ng) >= crease_cos {
            continue;
        }
        sharp_list.push(((a, b), f.min(g), f.max(g)));
        *count.entry(a).or_default() += 1;
        *count.entry(b).or_default() += 1;
    }
    sharp_list.sort_unstable_by_key(|x| x.0);
    let band_of: QuickMap<(u32, u32), u32> = sharp_list.iter().enumerate().map(|(i, x)| (x.0, i as u32)).collect();
    let unit = |k: usize| -> [f32; 3] { std::array::from_fn(|i| (i == k) as u32 as f32) };
    let mut points: Vec<Recipe> = Vec::new();
    let mut corner_pt: QuickMap<u32, u32> = QuickMap::default();
    let mut split_pt: QuickMap<(u32, u32), u32> = QuickMap::default();
    let mut moved_pt: QuickMap<u32, (u32, u32)> = QuickMap::default();
    let mut moves: Vec<(Vec<(u32, u8)>, f32)> = Vec::new();
    // Per face and corner: its points on the face's inner outline (point, weights): one, or two
    // for a cut corner.
    let mut reps: Vec<[Vec<(u32, [f32; 3])>; 3]> = Vec::with_capacity(faces.len());
    let mut sharp_edge: Vec<[bool; 3]> = Vec::with_capacity(faces.len());
    for (fi, f) in faces.iter().enumerate() {
        let cv: [bool; 3] = std::array::from_fn(|k| count.contains_key(&f.position[k]));
        let cr: [bool; 3] = std::array::from_fn(|k| band_of.contains_key(&key(f, k)));
        let mut corner_point = |k: usize, points: &mut Vec<Recipe>| -> u32 {
            *corner_pt.entry(f.position[k]).or_insert_with(|| {
                points.push(Recipe::Corner(fi as u32, k as u8));
                points.len() as u32 - 1
            })
        };
        let mut split = |near: usize, far: usize, points: &mut Vec<Recipe>| -> (u32, [f32; 3]) {
            let id = *split_pt.entry((f.position[near], f.position[far])).or_insert_with(|| {
                points.push(Recipe::Split(fi as u32, near as u8, far as u8));
                points.len() as u32 - 1
            });
            (id, mix3(unit(near), unit(far), t))
        };
        let r: [Vec<(u32, [f32; 3])>; 3] = std::array::from_fn(|k| {
            let (j, o) = ((k + 1) % 3, (k + 2) % 3);
            if cr[k] && cr[o] {
                points.push(Recipe::Inset(fi as u32, k as u8));
                let w = add(unit(k), add(scale(sub(unit(o), unit(k)), t), scale(sub(unit(j), unit(k)), t)));
                vec![(points.len() as u32 - 1, w)]
            } else if cr[o] {
                vec![split(k, j, &mut points)]
            } else if cr[k] {
                vec![split(k, o, &mut points)]
            } else if cv[k] {
                vec![split(k, o, &mut points), split(k, j, &mut points)]
            } else {
                vec![(corner_point(k, &mut points), unit(k))]
            }
        });
        for k in 0..3 {
            if cv[k] {
                moved_pt.entry(f.position[k]).or_insert_with(|| {
                    points.push(Recipe::Moved(fi as u32, k as u8, moves.len() as u32));
                    moves.push((Vec::new(), 0.0));
                    (points.len() as u32 - 1, moves.len() as u32 - 1)
                });
            }
        }
        reps.push(r);
        sharp_edge.push(cr);
    }
    let corner_of = |f: usize, p: u32| -> usize { (0..3).find(|&k| faces[f].position[k] == p).expect("corner") };
    let mut bands = Vec::with_capacity(sharp_list.len());
    for (i, &((a, b), f, g)) in sharp_list.iter().enumerate() {
        let inner = |face: usize, p: u32| reps[face][corner_of(face, p)][0].0;
        let mut edge_point = |p: u32, points: &mut Vec<Recipe>| -> u32 {
            *corner_pt.entry(p).or_insert_with(|| {
                points.push(Recipe::Corner(f as u32, corner_of(f, p) as u8));
                points.len() as u32 - 1
            })
        };
        let edge = [edge_point(a, &mut points), edge_point(b, &mut points)];
        // The bend (the angle between the faces' normals): each half turns by half of it.
        let bend = match (normals[f], normals[g]) {
            (Some(u), Some(v)) => dot(u, v).clamp(-1.0, 1.0).acos().to_degrees(),
            _ => 180.0,
        };
        let steps = if settings.band_step > 0.0 { ((bend / 2.0 / settings.band_step).ceil() as u32).clamp(1, level) } else { level };
        bands.push(BandRecipe { steps, rows: level, inner_f: [inner(f, a), inner(f, b)], inner_g: [inner(g, a), inner(g, b)], edge });
        moves[moved_pt[&a].1 as usize].0.push((i as u32, 0));
        moves[moved_pt[&b].1 as usize].0.push((i as u32, 1));
    }
    for (&p, &(_, m)) in &moved_pt {
        let n = moves[m as usize].0.len();
        moves[m as usize].1 = if n >= 2 && !border.contains_key(&p) { (if n >= 3 { corner } else { 1.0 }) / n as f32 } else { 0.0 };
    }
    let mut pieces: Vec<(usize, [u32; 3], [[f32; 3]; 3])> = Vec::new();
    let mut extras: Vec<Vec<ExtraRecipe>> = vec![Vec::new(); faces.len()];
    for (fi, f) in faces.iter().enumerate() {
        let r = &reps[fi];
        let cr = sharp_edge[fi];
        let outline: Vec<(u32, [f32; 3])> = r.iter().flatten().copied().collect();
        for i in 1..outline.len() - 1 {
            let p = [outline[0], outline[i], outline[i + 1]];
            pieces.push((fi, p.map(|x| x.0), p.map(|x| x.1)));
        }
        for k in 0..3 {
            if cr[k] {
                let j = (k + 1) % 3;
                let e = key(f, k);
                let band = band_of[&e];
                let (ka, kb) = if f.position[k] == e.0 { (k, j) } else { (j, k) };
                let lower = sharp_list[band as usize].1 == fi;
                extras[fi].push(ExtraRecipe::Half { band, lower, ka: ka as u8, kb: kb as u8, wa: r[ka][0].1, wb: r[kb][0].1 });
            }
        }
        for k in 0..3 {
            let p = f.position[k];
            let Some(&(centre, _)) = moved_pt.get(&p) else { continue };
            let o = (k + 2) % 3;
            let mut any = false;
            for edge in [k, o] {
                if !cr[edge] {
                    continue;
                }
                any = true;
                let e = key(f, edge);
                let band = band_of[&e];
                let lower = sharp_list[band as usize].1 == fi;
                extras[fi].push(ExtraRecipe::BandFan { centre, k: k as u8, band, end: (p != e.0) as u8, lower, line_w: r[k][0].1 });
            }
            if !any {
                let (a, b) = (r[k][0], r[k][1]);
                extras[fi].push(ExtraRecipe::CutFan { centre, k: k as u8, a: a.0, b: b.0, wa: a.1, wb: b.1, steps: level });
            }
        }
    }
    // Which piece corners share a normal: across every edge between exactly two pieces.
    let mut piece_edges: QuickMap<(u32, u32), Vec<(usize, usize)>> = QuickMap::default();
    for (i, p) in pieces.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (p.1[k], p.1[(k + 1) % 3]);
            if a != b {
                piece_edges.entry((a.min(b), a.max(b))).or_default().push((i, k));
            }
        }
    }
    let mut parent: Vec<usize> = (0..3 * pieces.len()).collect();
    let mut crease = vec![[true; 3]; pieces.len()];
    let corner_at = |piece: usize, point: u32| -> Option<usize> { (0..3).find(|&k| pieces[piece].1[k] == point).map(|k| 3 * piece + k) };
    for (&(a, b), list) in &piece_edges {
        let &[(f, kf), (g, kg)] = list.as_slice() else { continue };
        crease[f][kf] = false;
        crease[g][kg] = false;
        for p in [a, b] {
            if let (Some(x), Some(y)) = (corner_at(f, p), corner_at(g, p)) {
                let (rx, ry) = (find(&mut parent, x), find(&mut parent, y));
                parent[rx] = ry;
            }
        }
    }
    let mut number: QuickMap<usize, u32> = QuickMap::default();
    let group: Vec<[u32; 3]> = (0..pieces.len())
        .map(|i| {
            std::array::from_fn(|k| {
                let r = find(&mut parent, 3 * i + k);
                let n = number.len() as u32;
                *number.entry(r).or_insert(n)
            })
        })
        .collect();
    // Steps per edge, by its length on screen (bands first: their inner lines and edge share
    // their rows; then every other piece edge; the cut fans' lines are piece edges).
    let mut piece_steps = vec![[level; 3]; pieces.len()];
    if let (Some(screen), true) = (screen, settings.detail > 0.0) {
        let place = places(&points, faces, t);
        let length = |a: u32, b: u32| -> Option<f32> {
            let (p, q) = (screen(place[a as usize])?, screen(place[b as usize])?);
            Some(((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt())
        };
        let steps_for = |len: Option<f32>| len.map_or(level, |x| ((x / settings.detail).ceil() as u32).clamp(1, level));
        let mut steps: QuickMap<(u32, u32), u32> = QuickMap::default();
        let pair = |a: u32, b: u32| (a.min(b), a.max(b));
        for band in &mut bands {
            let lines = [band.inner_f, band.inner_g, band.edge];
            let longest = lines.iter().filter_map(|x| length(x[0], x[1])).fold(None, |m: Option<f32>, x| Some(m.map_or(x, |m| m.max(x))));
            band.rows = steps_for(longest);
            for x in lines {
                steps.insert(pair(x[0], x[1]), band.rows);
            }
        }
        for (i, piece) in pieces.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (piece.1[k], piece.1[(k + 1) % 3]);
                piece_steps[i][k] = *steps.entry(pair(a, b)).or_insert_with(|| steps_for(length(a, b)));
            }
        }
        for x in extras.iter_mut().flatten() {
            if let ExtraRecipe::CutFan { a, b, steps: n, .. } = x {
                *n = steps.get(&pair(*a, *b)).copied().unwrap_or(level);
            }
        }
    }
    let (mut extra_v, mut extra_t) = (0usize, 0usize);
    for x in extras.iter().flatten() {
        let n = |band: u32| bands[band as usize].steps as usize;
        let (v, t) = match *x {
            ExtraRecipe::Half { band, .. } => ((bands[band as usize].rows as usize + 1) * (n(band) + 1), 2 * bands[band as usize].rows as usize * n(band)),
            ExtraRecipe::BandFan { band, .. } => (n(band) + 2, n(band)),
            ExtraRecipe::CutFan { steps, .. } => (steps as usize + 2, steps as usize),
        };
        extra_v += v;
        extra_t += t;
    }
    let shade = shade_layout(faces, &|e| band_of.contains_key(&e), sharp_edge, t);
    Layout {
        faces: faces.len(),
        ids: faces.iter().map(|f| f.position).collect(),
        round: t,
        level,
        fill: settings.fill.clamp(0.0, 1.0),
        points,
        moves,
        pieces,
        piece_steps,
        group,
        groups: number.len(),
        crease,
        bands,
        extras,
        extra_v,
        extra_t,
        shade,
    }
}

/// This frame's rounded mesh from a part's layout and faces: the curved pieces (with their
/// corners' normals) and, for the visible faces, the bands' halves and fans.
/// The layout's points placed from the faces (moved points not yet moved).
fn places(points: &[Recipe], faces: &[Face], t: f32) -> Vec<[f32; 3]> {
    let at = |f: u32, k: u8| faces[f as usize].at[k as usize];
    points
        .iter()
        .map(|r| match *r {
            Recipe::Corner(f, k) | Recipe::Moved(f, k, _) => at(f, k),
            Recipe::Split(f, near, far) => mix3(at(f, near), at(f, far), t),
            Recipe::Inset(f, k) => {
                let (j, o) = ((k + 1) % 3, (k + 2) % 3);
                add(at(f, k), add(scale(sub(at(f, o), at(f, k)), t), scale(sub(at(f, j), at(f, k)), t)))
            }
        })
        .collect()
}

fn evaluate(layout: &Layout, faces: &[Face]) -> (Refined, Vec<[[f32; 3]; 3]>) {
    let unit = |k: usize| -> [f32; 3] { std::array::from_fn(|i| (i == k) as u32 as f32) };
    let mut place = places(&layout.points, faces, layout.round);
    let point = |i: u32, place: &[[f32; 3]]| -> Point { (i, place[i as usize], [0.0; 3]) };
    // Band b's grid: rows + 1 rows along it, 2·steps + 1 points across each.
    let across = |b: u32| (2 * layout.bands[b as usize].steps + 1) as usize;
    let grids: Vec<Vec<[f32; 3]>> = layout
        .bands
        .iter()
        .map(|b| {
            let (a, l) = (2 * b.steps, b.rows);
            let mut pts = Vec::with_capacity((l as usize + 1) * (a as usize + 1));
            for s in 0..=l {
                let lo = straight_point(&point(b.inner_f[0], &place), &point(b.inner_f[1], &place), s, l);
                let hi = straight_point(&point(b.inner_g[0], &place), &point(b.inner_g[1], &place), s, l);
                let e = straight_point(&point(b.edge[0], &place), &point(b.edge[1], &place), s, l);
                // Across: the cubic from lo to hi with its controls on the faces' lines toward the
                // edge, k of the way (2/3: the quadratic through the edge as control; 4/3: through
                // the edge at the middle). Tangent to both faces either way.
                let k = 2.0 / 3.0 * (1.0 + layout.fill);
                let (c0, c1) = (mix3(lo, e, k), mix3(hi, e, k));
                for i in 0..=a {
                    let u = i as f32 / a as f32;
                    let v = 1.0 - u;
                    pts.push(add(add(scale(lo, v * v * v), scale(c0, 3.0 * v * v * u)), add(scale(c1, 3.0 * v * u * u), scale(hi, u * u * u))));
                }
            }
            pts
        })
        .collect();
    for (i, r) in layout.points.iter().enumerate() {
        if let Recipe::Moved(_, _, m) = *r {
            let (list, factor) = &layout.moves[m as usize];
            if *factor > 0.0 {
                let base = place[i];
                let sum = list.iter().fold([0.0; 3], |s, &(band, end)| add(s, sub(grids[band as usize][end as usize * layout.bands[band as usize].rows as usize * across(band) + layout.bands[band as usize].steps as usize], base)));
                place[i] = add(base, scale(sum, *factor));
            }
        }
    }
    // Normals: per group, the angle-weighted original face normals of its corners.
    let original: Vec<Option<[f32; 3]>> = faces.iter().map(face_normal).collect();
    let mut sums = vec![[0.0f32; 3]; layout.groups];
    for (i, p) in layout.pieces.iter().enumerate() {
        let Some(n) = original[p.0] else { continue };
        let q = p.1.map(|x| place[x as usize]);
        for k in 0..3 {
            let angle = match (normalize(sub(q[(k + 1) % 3], q[k])), normalize(sub(q[(k + 2) % 3], q[k]))) {
                (Some(u), Some(v)) => fast_acos(dot(u, v)),
                _ => 0.0,
            };
            let g = layout.group[i][k] as usize;
            sums[g] = add(sums[g], scale(n, angle));
        }
    }
    let normals: Vec<[[f32; 3]; 3]> = layout
        .pieces
        .iter()
        .enumerate()
        .map(|(i, p)| std::array::from_fn(|k| normalize(sums[layout.group[i][k] as usize]).or(original[p.0]).unwrap_or([0.0, 0.0, 1.0])))
        .collect();
    let mut out = Refined {
        faces: layout.pieces.iter().map(|p| Face { position: p.1, vertex: [0; 3], at: p.1.map(|x| place[x as usize]), visible: faces[p.0].visible, uv: faces[p.0].uv }).collect(),
        parent: layout.pieces.iter().map(|p| p.0).collect(),
        weights: layout.pieces.iter().map(|p| p.2).collect(),
        extra_v: Vec::with_capacity(layout.extra_v),
        extra_t: Vec::with_capacity(layout.extra_t),
        extra_at: vec![[0; 4]; faces.len()],
    };
    // Point i of a half's row (0 at the face's inner line, steps at the edge), in the band's row.
    let row = |band: u32, lower: bool, i: u32| -> usize {
        let a = layout.bands[band as usize].steps;
        if lower { i as usize } else { (2 * a - i) as usize }
    };
    for (fi, list) in layout.extras.iter().enumerate() {
        if !faces[fi].visible {
            continue;
        }
        let (v0, t0) = (out.extra_v.len(), out.extra_t.len());
        let (ev, et) = (&mut out.extra_v, &mut out.extra_t);
        // Indices count from the face's first extra vertex.
        let start = v0 as u32;
        for x in list {
            match *x {
                ExtraRecipe::Half { band, lower, ka, kb, wa, wb } => {
                    let g = &grids[band as usize];
                    let (n, w, l) = (layout.bands[band as usize].steps, across(band), layout.bands[band as usize].rows);
                    let base = ev.len() as u32 - start;
                    for s in 0..=l {
                        let xs = s as f32 / l as f32;
                        let (line, edge) = (mix3(wa, wb, xs), mix3(unit(ka as usize), unit(kb as usize), xs));
                        for i in 0..=n {
                            ev.push((g[s as usize * w + row(band, lower, i)], mix3(line, edge, i as f32 / n as f32)));
                        }
                    }
                    let index = |s: u32, i: u32| base + s * (n + 1) + i;
                    for s in 0..l {
                        for i in 0..n {
                            et.push([index(s, i), index(s + 1, i), index(s + 1, i + 1)]);
                            et.push([index(s, i), index(s + 1, i + 1), index(s, i + 1)]);
                        }
                    }
                }
                ExtraRecipe::BandFan { centre, k, band, end, lower, line_w } => {
                    let g = &grids[band as usize];
                    let (n, w) = (layout.bands[band as usize].steps, across(band));
                    let s = end as usize * layout.bands[band as usize].rows as usize;
                    let base = ev.len() as u32 - start;
                    ev.push((place[centre as usize], unit(k as usize)));
                    ev.extend((0..=n).map(|i| (g[s * w + row(band, lower, i)], mix3(line_w, unit(k as usize), i as f32 / n as f32))));
                    et.extend((0..n).map(|i| [base, base + 1 + i, base + 2 + i]));
                }
                ExtraRecipe::CutFan { centre, k, a, b, wa, wb, steps: l } => {
                    let base = ev.len() as u32 - start;
                    ev.push((place[centre as usize], unit(k as usize)));
                    let (pa, pb) = (point(a, &place), point(b, &place));
                    ev.extend((0..=l).map(|s| (straight_point(&pa, &pb, s, l), mix3(wa, wb, s as f32 / l as f32))));
                    et.extend((0..l).map(|i| [base, base + 2 + i, base + 1 + i]));
                }
            }
        }
        out.extra_at[fi] = [v0 as u32, out.extra_v.len() as u32, t0 as u32, out.extra_t.len() as u32];
    }
    (out, normals)
}

/// A colour's four bytes as numbers (blue, green, red, alpha).
fn unpack(c: u32) -> [f32; 4] {
    std::array::from_fn(|i| ((c >> (8 * i)) & 0xff) as f32)
}

fn pack(c: [f32; 4]) -> u32 {
    pack_two(c, [0.0; 4])[0]
}

/// Two colours at once: one vector of bytes. Halves round up; the conversion to a byte takes
/// anything outside 0 to 255 to its nearer end.
#[inline(always)]
fn pack_two(a: [f32; 4], b: [f32; 4]) -> [u32; 2] {
    [a, b].map(|c| u32::from_le_bytes(c.map(|v| (v + 0.5) as u8)))
}

fn mix4(a: [f32; 4], b: [f32; 4], s: f32) -> [f32; 4] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * s)
}

/// Smooth shading (`Settings::shading`; without it feet look like
/// bricks). The game lights its models per vertex with the corners of a hard edge apart, so each
/// face of a box keeps its own shade and a rounded edge showed it as a step in the middle of its
/// band. Here every colour (diffuse and specular) comes from:
/// - per face corner, the average of the game's colours at that position over the visible faces
///   of its smooth group (joined across edges that are not sharp): smooth edges shade smoothly;
/// - across a rounded edge's band, from the face's own colour at its inner line to the average of
///   every visible face at the edge's ends (the edge's middle, where both halves meet with the same
///   colour), as the band's normal turns from one face to the other.
pub struct Shade<'a> {
    layout: &'a ShadeLayout,
    /// Per smooth group and per position: average (diffuse, specular). A group or position with no visible
    /// face (a culled face's corner) has its position's, else the part's average.
    group: Vec<[[f32; 4]; 2]>,
    position: Vec<[[f32; 4]; 2]>,
}

/// A dropped `Shade`'s vectors and its sums, for the next part's (`Shade::new`).
#[derive(Default)]
struct ShadeVectors {
    group_sums: Vec<([u32; 8], u32)>,
    position_sums: Vec<([u32; 8], u32)>,
    group: Vec<[[f32; 4]; 2]>,
    position: Vec<[[f32; 4]; 2]>,
}

thread_local! {
    static SHADE_VECTORS: RefCell<ShadeVectors> = RefCell::new(ShadeVectors::default());
}

impl Drop for Shade<'_> {
    fn drop(&mut self) {
        SHADE_VECTORS.with_borrow_mut(|v| {
            v.group = std::mem::take(&mut self.group);
            v.position = std::mem::take(&mut self.position);
        });
    }
}

impl<'a> Shade<'a> {
    pub fn new(layout: &'a ShadeLayout, drawn: &[[u16; 3]], visible: &[usize], vertices: &[Vertex]) -> Shade<'a> {
        let ShadeVectors { group_sums: mut groups, position_sums: mut positions, mut group, mut position } = SHADE_VECTORS.take();
        const NONE: ([u32; 8], u32) = ([0; 8], 0);
        let add = |to: &mut ([u32; 8], u32), x: ([u32; 8], u32)| {
            to.0 = std::array::from_fn(|i| to.0[i] + x.0[i]);
            to.1 += x.1;
        };
        groups.clear();
        groups.resize(layout.groups, NONE);
        for (t, &f) in drawn.iter().zip(visible) {
            for (&i, &g) in t.iter().zip(&layout.group[f]) {
                let v = &vertices[i as usize];
                let bytes = (v.diffuse as u64 | (v.specular as u64) << 32).to_le_bytes();
                add(&mut groups[g as usize], (bytes.map(u32::from), 1));
            }
        }
        positions.clear();
        positions.resize(layout.positions, NONE);
        let mut all = NONE;
        for (&g, &p) in groups.iter().zip(&layout.group_pos) {
            add(&mut positions[p as usize], g);
            add(&mut all, g);
        }
        let average = |x: &([u32; 8], u32), none: [[f32; 4]; 2]| {
            let [a, b, c, d, e, f, g, h] = x.0.map(|v| v as f32 / x.1 as f32);
            if x.1 > 0 { [[a, b, c, d], [e, f, g, h]] } else { none }
        };
        let mean = average(&all, [[0.0; 4]; 2]);
        position.clear();
        position.extend(positions.iter().map(|x| average(x, mean)));
        group.clear();
        group.extend(groups.iter().zip(&layout.group_pos).map(|(x, &p)| average(x, position[p as usize])));
        SHADE_VECTORS.with_borrow_mut(|v| {
            v.group_sums = groups;
            v.position_sums = positions;
        });
        Shade { layout, group, position }
    }

    /// The colours at weights `w` of face `f`.
    pub fn colour(&self, f: usize, w: [f32; 3]) -> (u32, u32) {
        let l = self.layout;
        let own = l.group[f].map(|g| self.group[g as usize]);
        let mut c: [[f32; 4]; 2] = std::array::from_fn(|x| std::array::from_fn(|i| (0..3).map(|k| own[k][x][i] * w[k]).sum()));
        if l.round > 0.0 {
            // Each sharp edge's pull: 0 at the face's inner line (its opposite corner's weight
            // `round` there), 1 on the edge. On an edge only that edge's colour counts (its weight
            // e / (1 - e) outgrows every other), so both faces along it agree there; at a corner
            // of two the edges' colours are the same, the corner's.
            let (mut sum, mut total, mut most) = ([[0.0f32; 4]; 2], 0.0f32, 0.0f32);
            for k in 0..3 {
                if !l.sharp[f][k] {
                    continue;
                }
                let (j, o) = ((k + 1) % 3, (k + 2) % 3);
                let e = (1.0 - w[o] / l.round).clamp(0.0, 1.0);
                if e <= 0.0 {
                    continue;
                }
                let along = if w[k] + w[j] > 1e-6 { w[j] / (w[k] + w[j]) } else { 0.5 };
                let (a, b) = (self.position[l.pos[f][k] as usize], self.position[l.pos[f][j] as usize]);
                let weight = e / (1.0 - e).max(1e-6);
                for x in 0..2 {
                    sum[x] = std::array::from_fn(|i| sum[x][i] + weight * (a[x][i] + (b[x][i] - a[x][i]) * along));
                }
                total += weight;
                most = most.max(e);
            }
            if total > 0.0 {
                c = std::array::from_fn(|x| mix4(c[x], sum[x].map(|v| v / total), most));
            }
        }
        (pack(c[0]), pack(c[1]))
    }
}

/// The draw's projection, fitted to its vertices and the visible faces' corners.
fn fit_draw(faces: &[Face], visible: &[usize], drawn: &[[u16; 3]], vertices: &[Vertex], transform: &Transform, perspective: bool) -> Option<Projection> {
    /// The pairs and which vertices are in them, kept from one part to the next, and the last fit.
    #[derive(Default)]
    struct Fit {
        pairs: Vec<([f32; 3], Vertex)>,
        seen: Vec<bool>,
        last: Option<Projection>,
    }
    thread_local! {
        static FIT: RefCell<Fit> = RefCell::new(Fit::default());
    }
    let (turn, shift) = transform.combined();
    FIT.with_borrow_mut(|Fit { pairs, seen, last }| {
        pairs.clear();
        seen.clear();
        seen.resize(vertices.len(), false);
        for (t, &f) in drawn.iter().zip(visible) {
            for k in 0..3 {
                let i = t[k] as usize;
                if !std::mem::replace(&mut seen[i], true) {
                    let p = faces[f].at[k];
                    pairs.push((std::array::from_fn(|r| turn[3 * r] * p[0] + turn[3 * r + 1] * p[1] + turn[3 * r + 2] * p[2] + shift[r]), vertices[i]));
                }
            }
        }
        // Every part is drawn by the same camera, so the last part's fit nearly always holds.
        if !last.is_some_and(|l| l.perspective == perspective && l.holds(pairs, SAME_CAMERA)) {
            *last = Projection::fit(pairs, perspective);
        }
        *last
    })
}

/// The last part's projection serves a part whose vertices it misses by no more than this share of
/// what a fit of its own may miss them by (`Projection::fit`).
const SAME_CAMERA: f32 = 0.2;

/// A rounded layout for a part's draw, its edges' steps measured on the draw's screen.
fn layout_for_draw(faces: &[Face], drawn: &[[u16; 3]], vertices: &[Vertex], transform: &Transform, perspective: bool, settings: &Settings, level: u32) -> Layout {
    let visible: Vec<usize> = (0..faces.len()).filter(|&i| faces[i].visible).collect();
    let projection = (visible.len() == drawn.len()).then(|| fit_draw(faces, &visible, drawn, vertices, transform, perspective)).flatten();
    let screen = |p: [f32; 3]| projection.and_then(|pr| pr.apply(transform.apply(p))).map(|v| [v.x, v.y]);
    build_layout(faces, settings, level, projection.is_some().then_some(&screen as &dyn Fn([f32; 3]) -> Option<[f32; 2]>))
}

/// The part's drawn triangles (`drawn[t]` is visible face t's corners) smoothed: new vertices and
/// indices, or None to draw as given.
/// `layout`: the part's rounded layout when one is kept (`refine`), else it is worked out here.
/// `sources`: as `refine`'s.
#[allow(clippy::too_many_arguments)]
pub fn smooth(faces: &[Face], drawn: &[[u16; 3]], vertices: &[Vertex], transform: &Transform, perspective: bool, settings: Settings, layout: Option<&Layout>, mut sources: Option<&mut Vec<Source>>) -> Option<(Vec<Vertex>, Vec<u16>)> {
    let level = settings.level.clamp(1, 8);
    let visible: Vec<usize> = (0..faces.len()).filter(|&i| faces[i].visible).collect();
    if visible.len() != drawn.len() || (level == 1 && settings.round <= 0.0) {
        return None;
    }
    let projection = fit_draw(faces, &visible, drawn, vertices, transform, perspective)?;
    let rounded = settings.round > 0.0;
    let level = if rounded { level.max(2) } else { level };
    // Rounded: every edge between two curved pieces is smooth (the sharp ones became bands), each
    // piece taking its original face's normal, so the inside stays flat where it meets a band.
    let built;
    let mut piece_steps: Option<&[[u32; 3]]> = None;
    let mut kept: Option<&Layout> = None;
    let (refined, normals, crease) = if rounded {
        let layout = match layout {
            Some(x) if x.level == level => x,
            _ => {
                built = layout_for_draw(faces, drawn, vertices, transform, perspective, &settings, level);
                &built
            }
        };
        let (refined, normals) = evaluate(layout, faces);
        piece_steps = Some(&layout.piece_steps);
        kept = Some(layout);
        (refined, normals, std::borrow::Cow::Borrowed(&layout.crease))
    } else {
        let refined = Refined::identity(faces);
        let (normals, crease) = corner_normals(&refined.faces, settings.crease_cos);
        (refined, normals, std::borrow::Cow::Owned(crease))
    };
    // Each face's pieces, flat: `children[first[f]..first[f + 1]]` (two lists, not one per face).
    let mut first = vec![0u32; faces.len() + 1];
    for &p in &refined.parent {
        first[p + 1] += 1;
    }
    for f in 0..faces.len() {
        first[f + 1] += first[f];
    }
    let mut children = vec![0u32; refined.parent.len()];
    let mut next = first.clone();
    for (i, &p) in refined.parent.iter().enumerate() {
        children[next[p] as usize] = i as u32;
        next[p] += 1;
    }
    // Room for every vertex and index at once (growing the lists while filling them cost a lot).
    let per = ((level + 1) * (level + 2) / 2) as usize;
    let pieces = refined.faces.len().max(drawn.len());
    let mut out_v: Vec<Vertex> = Vec::with_capacity(per * pieces + refined.extra_v.len());
    let mut out_i: Vec<u16> = Vec::with_capacity(3 * (level * level) as usize * pieces + 3 * refined.extra_t.len());
    let shade = kept.filter(|_| settings.shading).map(|layout| Shade::new(&layout.shade, drawn, &visible, vertices));
    for (t, &f) in drawn.iter().zip(&visible) {
        let corners = t.map(|i| vertices[i as usize]);
        // The game's colours and texture coordinates at weights `b` of the original face.
        let attributes = |v: &mut Vertex, b: [f32; 3]| {
            if let Some(shade) = &shade {
                (v.diffuse, v.specular) = shade.colour(f, b);
            } else {
                v.diffuse = blend_colour(corners.map(|c| c.diffuse), b);
                v.specular = blend_colour(corners.map(|c| c.specular), b);
            }
            v.u = (0..3).map(|k| corners[k].u * b[k]).sum();
            v.v = (0..3).map(|k| corners[k].v * b[k]).sum();
        };
        let mut from = |weights: [f32; 3]| {
            if let Some(sources) = sources.as_deref_mut() {
                sources.push(Source { face: f as u32, weights });
            }
        };
        for &s in &children[first[f] as usize..first[f + 1] as usize] {
            let s = s as usize;
            let face = &refined.faces[s];
            let wt = refined.weights[s];
            let in_parent = |w: [f32; 3]| -> [f32; 3] { std::array::from_fn(|i| w[0] * wt[0][i] + w[1] * wt[1][i] + w[2] * wt[2][i]) };
            if !rounded && (crease[s] == [true; 3] || level == 1) {
                let base = out_v.len();
                out_v.extend(corners);
                [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].into_iter().for_each(&mut from);
                out_i.extend([base, base + 1, base + 2].map(|x| x as u16));
                continue;
            }
            let patch = Patch::new(face, &normals[s], &crease[s]);
            // Each edge's steps (its neighbour cuts it the same); the grid as fine as the finest.
            let n = piece_steps.map_or([level; 3], |x| x[s]);
            let m = n[0].max(n[1]).max(n[2]).max(1);
            // Sample (i, j): weights (m - i - j, i, j) / m for corners 0, 1, 2. A sample on an edge
            // cut more coarsely moves to that edge's nearest own step (the triangles it collapses
            // are left out), so the edge is exactly its neighbour's.
            let key = |i: u32, j: u32| -> (u8, u32, u32) {
                let l = [m - i - j, i, j];
                if let Some(k) = (0..3).find(|&k| l[k] == m) {
                    return (0, k as u32, 0);
                }
                if let Some(k) = (0..3).find(|&k| l[(k + 2) % 3] == 0) {
                    let r = (2 * l[(k + 1) % 3] * n[k] + m) / (2 * m);
                    return match r {
                        0 => (0, k as u32, 0),
                        r if r == n[k] => (0, (k as u32 + 1) % 3, 0),
                        r => (1, k as u32, r),
                    };
                }
                (2, i, j)
            };
            let mut made: Vec<((u8, u32, u32), usize)> = Vec::new();
            let mut grid = Vec::with_capacity(((m + 1) * (m + 2) / 2) as usize);
            for j in 0..=m {
                for i in 0..=(m - j) {
                    let k = key(i, j);
                    if let Some(&(_, at)) = made.iter().find(|x| x.0 == k) {
                        grid.push(at);
                        continue;
                    }
                    let unit = |c: u32| -> [f32; 3] { std::array::from_fn(|x| (x as u32 == c) as u32 as f32) };
                    let (place, w) = match k {
                        (0, c, _) => (patch.p[c as usize], unit(c)),
                        (1, e, r) => (patch.edge_point(e as usize, r, n[e as usize]), mix3(unit(e), unit((e + 1) % 3), r as f32 / n[e as usize] as f32)),
                        _ => (patch.point([m - i - j, i, j], m), [m - i - j, i, j].map(|x| x as f32 / m as f32)),
                    };
                    let mut v = projection.apply(transform.apply(place))?;
                    attributes(&mut v, in_parent(w));
                    let at = out_v.len();
                    out_v.push(v);
                    from(in_parent(w));
                    made.push((k, at));
                    grid.push(at);
                }
            }
            let index = |i: u32, j: u32| -> usize { grid[(j * (m + 1) - j * (j.saturating_sub(1)) / 2 + i) as usize] };
            let mut triangle = |t: [usize; 3]| {
                if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                    out_i.extend(t.map(|x| x as u16));
                }
            };
            for j in 0..m {
                for i in 0..(m - j) {
                    triangle([index(i, j), index(i + 1, j), index(i, j + 1)]);
                    if i + j + 1 < m {
                        triangle([index(i + 1, j), index(i + 1, j + 1), index(i, j + 1)]);
                    }
                }
            }
            if out_v.len() > u16::MAX as usize {
                return None;
            }
        }
        if let Some(&[v0, v1, t0, t1]) = refined.extra_at.get(f) {
            let base = out_v.len() as u32;
            for &(at, w) in &refined.extra_v[v0 as usize..v1 as usize] {
                let mut v = projection.apply(transform.apply(at))?;
                attributes(&mut v, w);
                out_v.push(v);
                from(w);
            }
            out_i.extend(refined.extra_t[t0 as usize..t1 as usize].iter().flatten().map(|&i| (base + i) as u16));
        }
        if out_v.len() > u16::MAX as usize {
            return None;
        }
    }
    Some((out_v, out_i))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn face(position: [u32; 3], at: [[f32; 3]; 3]) -> Face {
        Face { position, vertex: [0; 3], at, visible: true, uv: [[0.0; 2]; 3] }
    }

    /// An octahedron: every edge bends by about 109°.
    fn octahedron() -> Vec<Face> {
        let p = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
        let tris = [[0, 2, 4], [2, 1, 4], [1, 3, 4], [3, 0, 4], [2, 0, 5], [1, 2, 5], [3, 1, 5], [0, 3, 5]];
        tris.iter().map(|t| face(t.map(|i| i as u32), t.map(|i| p[i]))).collect()
    }

    #[test]
    fn the_fast_acos_is_close() {
        for i in 0..=2000 {
            let x = i as f32 / 1000.0 - 1.0;
            assert!((fast_acos(x) - x.acos()).abs() < 1e-4, "{x}");
        }
    }

    #[test]
    fn creases_follow_the_angle() {
        let faces = octahedron();
        // 109° between faces: creases at 60°, smooth at 120°.
        let (_, crease) = corner_normals(&faces, 60f32.to_radians().cos());
        assert!(crease.iter().all(|c| *c == [true; 3]));
        let (normals, crease) = corner_normals(&faces, 120f32.to_radians().cos());
        assert!(crease.iter().all(|c| *c == [false; 3]));
        // Smooth: a corner's normal points from the centre through it.
        for (f, n) in faces.iter().zip(&normals) {
            for k in 0..3 {
                assert!(dot(n[k], f.at[k]) > 0.999, "{:?} {:?}", n[k], f.at[k]);
            }
        }
    }

    #[test]
    fn smooth_patches_bulge_toward_the_sphere_and_share_edges() {
        let faces = octahedron();
        let (normals, crease) = corner_normals(&faces, 120f32.to_radians().cos());
        let patches: Vec<Patch> = faces.iter().zip(normals.iter().zip(&crease)).map(|(f, (n, c))| Patch::new(f, n, c)).collect();
        // The middle of a face moves outward (the flat face's middle is 0.577 from the centre).
        let mid = patches[0].point([1, 1, 1], 3);
        let r = dot(mid, mid).sqrt();
        assert!(r > 0.7 && r < 1.1, "{r}");
        // Faces 0 (0, 2, 4) and 1 (2, 1, 4) share edge 2-4: edge 1 of face 0 (corners 2 -> 4) and
        // edge 2 of face 1 (corners 4 -> 2): the same points, bit for bit.
        for s in 0..=4 {
            assert_eq!(patches[0].edge_point(1, s, 4), patches[1].edge_point(2, 4 - s, 4));
        }
    }

    #[test]
    fn crease_edges_stay_straight() {
        let faces = octahedron();
        let (normals, crease) = corner_normals(&faces, 60f32.to_radians().cos());
        let p = Patch::new(&faces[0], &normals[0], &crease[0]);
        // Edge 0 from (1, 0, 0) to (0, 1, 0): its middle is the straight line's.
        let m = p.edge_point(0, 1, 2);
        assert!((m[0] - 0.5).abs() < 1e-6 && (m[1] - 0.5).abs() < 1e-6 && m[2].abs() < 1e-6, "{m:?}");
    }

    #[test]
    fn the_projection_is_fitted_and_new_points_follow_it() {
        // Perspective: x = 320 + 300 · cx / cz, y = 240 - 300 · cy / cz, z = -cz, rhw = 1/z.
        let project = |c: [f32; 3]| Vertex { x: 320.0 + 300.0 * c[0] / c[2], y: 240.0 - 300.0 * c[1] / c[2], z: -c[2], rhw: -1.0 / c[2], diffuse: 0, specular: 0, u: 0.0, v: 0.0 };
        let cs = [[0.1, 0.2, -1.0], [-0.3, 0.1, -1.2], [0.2, -0.2, -0.9], [0.0, 0.3, -1.1]];
        let pairs: Vec<_> = cs.iter().map(|&c| (c, project(c))).collect();
        let p = Projection::fit(&pairs, true).expect("fits");
        let q = p.apply([0.05, -0.1, -1.05]).unwrap();
        let r = project([0.05, -0.1, -1.05]);
        assert!((q.x - r.x).abs() < 1e-3 && (q.y - r.y).abs() < 1e-3 && (q.z - r.z).abs() < 1e-6 && (q.rhw - r.rhw).abs() < 1e-5);
        // A vertex off the projection: no fit.
        let mut bad = pairs.clone();
        bad[0].1.x += 1.0;
        assert!(Projection::fit(&bad, true).is_none());
    }

    #[test]
    fn a_smoothed_draw_has_level_squared_triangles_per_face() {
        let faces = octahedron();
        let mut vertices = Vec::new();
        let mut drawn = Vec::new();
        // Orthographic: screen = 100 · camera + 300, depth = camera z + 2.
        for f in &faces {
            let base = vertices.len() as u16;
            for p in f.at {
                vertices.push(Vertex { x: 100.0 * p[0] + 300.0, y: 100.0 * p[1] + 300.0, z: p[2] + 2.0, rhw: 1.0, diffuse: 0xff80_4020, specular: 0, u: p[0], v: p[1] });
            }
            drawn.push([base, base + 1, base + 2]);
        }
        let s = Settings { level: 3, crease_cos: 120f32.to_radians().cos(), round: 0.0, corner: 1.0, band_step: 0.0, detail: 0.0, fill: 0.0, shading: false };
        let (v, i) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, s, None, None).expect("smoothed");
        assert_eq!(i.len(), 3 * 9 * faces.len());
        assert_eq!(v.len(), 10 * faces.len());
        assert!(v.iter().all(|x| x.diffuse == 0xff80_4020));
        // Sharp at 60°: every face is a box-like face, drawn as it was.
        let s = Settings { level: 3, crease_cos: 60f32.to_radians().cos(), round: 0.0, corner: 1.0, band_step: 0.0, detail: 0.0, fill: 0.0, shading: false };
        let (v, i) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, s, None, None).expect("drawn");
        assert_eq!((v.len(), i.len()), (24, 24));
    }

    /// A cube from -1 to 1, wound outward, two triangles a side.
    pub(crate) fn cube() -> Vec<Face> {
        let p = |i: u32| -> [f32; 3] { [if i & 1 != 0 { 1.0 } else { -1.0 }, if i & 2 != 0 { 1.0 } else { -1.0 }, if i & 4 != 0 { 1.0 } else { -1.0 }] };
        let quads = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]];
        let mut faces = Vec::new();
        for q in quads {
            for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                let mut t: [u32; 3] = t;
                let at = t.map(p);
                let centre = scale(add(add(at[0], at[1]), at[2]), 1.0 / 3.0);
                if dot(cross(sub(at[1], at[0]), sub(at[2], at[0])), centre) < 0.0 {
                    t.swap(1, 2);
                }
                faces.push(face(t, t.map(p)));
            }
        }
        faces
    }

    /// The cube drawn orthographically: screen = 100 · model + 300, depth = model z + 2.
    pub(crate) fn cube_draw() -> (Vec<Face>, Vec<Vertex>, Vec<[u16; 3]>) {
        let faces = cube();
        let mut vertices = Vec::new();
        let mut drawn = Vec::new();
        for f in &faces {
            let base = vertices.len() as u16;
            for p in f.at {
                vertices.push(Vertex { x: 100.0 * p[0] + 300.0, y: 100.0 * p[1] + 300.0, z: p[2] + 2.0, rhw: 1.0, diffuse: 0xffff_ffff, specular: 0, u: 0.0, v: 0.0 });
            }
            drawn.push([base, base + 1, base + 2]);
        }
        (faces, vertices, drawn)
    }

    #[test]
    fn a_rounded_cube_has_no_cracks() {
        let (faces, vertices, drawn) = cube_draw();
        // band_step 0: every band `level` steps across; 30: the cube's 90° edges 2 steps a half,
        // so the steps across differ from those along; 10: 5 (as many as the level).
        // detail: edges cut by their length on screen, so pieces mix edges of different steps.
        let mut cases = vec![];
        for (level, band_step) in [(2, 0.0), (3, 0.0), (5, 0.0), (2, 30.0), (3, 30.0), (5, 30.0), (5, 10.0)] {
            cases.push((level, band_step, 0.0));
        }
        for detail in [5.0, 12.0, 20.0, 35.0, 60.0, 1000.0] {
            cases.push((5, 30.0, detail));
            cases.push((3, 0.0, detail));
        }
        // fill: the bands as cubics passing closer to the edge (0.5, 0.9). At 1 the band's middle
        // is the edge itself, so a corner where the bands meet stays put and its fans begin with
        // zero-area triangles over the band's middle line: no crack, but edges shared by four.
        let cases: Vec<(u32, f32, f32, f32)> = cases.iter().flat_map(|&(l, b, d)| [(l, b, d, 0.0), (l, b, d, 0.5), (l, b, d, 0.9)]).collect();
        for (level, band_step, detail, fill) in cases {
            let s = Settings { level, crease_cos: 60f32.to_radians().cos(), round: 0.2, corner: 1.0, band_step, detail, fill, shading: false };
            if level == 5 && detail == 35.0 {
                // The test means something: pieces with edges of different steps.
                let layout = layout_for_draw(&faces, &drawn, &vertices, &Transform::IDENTITY, false, &s, 5);
                assert!(layout.piece_steps.iter().any(|n| n.iter().min() != n.iter().max()), "{:?}", layout.piece_steps);
            }
            let (v, i) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, s, None, None).expect("smoothed");
            // Every edge of every triangle, by its ends' exact bits, is shared by exactly two.
            let bits = |x: &Vertex| [x.x.to_bits(), x.y.to_bits(), x.z.to_bits()];
            let mut edges: std::collections::HashMap<([u32; 3], [u32; 3]), u32> = std::collections::HashMap::new();
            for t in i.chunks_exact(3) {
                for k in 0..3 {
                    let (a, b) = (bits(&v[t[k] as usize]), bits(&v[t[(k + 1) % 3] as usize]));
                    if a != b {
                        *edges.entry((a.min(b), a.max(b))).or_default() += 1;
                    }
                }
            }
            let open = edges.values().filter(|&&n| n != 2).count();
            let mut counts = std::collections::BTreeMap::new();
            for &n in edges.values() {
                *counts.entry(n).or_insert(0) += 1;
            }
            assert_eq!(open, 0, "level {level}, band step {band_step}, detail {detail}, fill {fill}: {open} of {} edges not shared by two triangles (edges by triangles sharing them: {counts:?})", edges.len());
        }
    }

    #[test]
    fn a_rounded_cube_stays_flat_in_the_middle_of_its_sides() {
        let (faces, vertices, drawn) = cube_draw();
        let s = Settings { level: 3, crease_cos: 60f32.to_radians().cos(), round: 0.2, corner: 1.0, band_step: 0.0, detail: 0.0, fill: 0.0, shading: false };
        let (v, _) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, s, None, None).expect("smoothed");
        // Inside the cube (screen 200..400, depth 1..3), with points still on the sides' planes.
        assert!(v.iter().all(|x| x.x >= 200.0 - 1e-3 && x.x <= 400.0 + 1e-3 && x.z >= 1.0 - 1e-5 && x.z <= 3.0 + 1e-5));
        assert!(v.iter().filter(|x| (x.x - 400.0).abs() < 1e-3).count() > 10);
        // The corner (1, 1, 1) itself is gone.
        assert!(!v.iter().any(|x| (x.x - 400.0).abs() < 1e-3 && (x.y - 400.0).abs() < 1e-3 && (x.z - 3.0).abs() < 1e-5));
    }

    #[test]
    fn a_full_band_passes_through_the_edge() {
        // The cube's corners are at ±1: with fill 1 (and corners not pushed in) the band's middle
        // reaches the original edge, so the shape keeps its size; with fill 0 it stays inside.
        let (faces, vertices, drawn) = cube_draw();
        let reach = |fill: f32| -> f32 {
            let s = Settings { level: 4, crease_cos: 60f32.to_radians().cos(), round: 0.2, corner: 0.0, band_step: 0.0, detail: 0.0, fill, shading: false };
            let (v, _) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, s, None, None).expect("smoothed");
            // Model x and y from the draw's vertices (x = 100·p + 300, z = p + 2): the farthest
            // point along (1, 1) near the middle of the edge from (1, 1, -1) to (1, 1, 1).
            v.iter().filter(|p| (p.z - 2.0).abs() < 0.2).map(|p| ((p.x - 300.0) / 100.0 + (p.y - 300.0) / 100.0) / 2.0).fold(f32::MIN, f32::max)
        };
        assert!((reach(1.0) - 1.0).abs() < 1e-4, "{}", reach(1.0));
        assert!(reach(0.0) < 0.97, "{}", reach(0.0));
        assert!(reach(0.5) > reach(0.0) && reach(0.5) < reach(1.0));
    }

    #[test]
    fn a_kept_layout_follows_a_new_pose_without_cracks() {
        let (faces, vertices, drawn) = cube_draw();
        let s = Settings { level: 3, crease_cos: 60f32.to_radians().cos(), round: 0.33, corner: 2.0, band_step: 0.0, detail: 0.0, fill: 0.0, shading: false };
        let layout = build_layout(&faces, &s, 3, None);
        // Another pose: the top four corners pushed sideways and up (same faces, same ids).
        let posed: Vec<Face> = faces.iter().map(|f| Face { at: f.at.map(|p| if p[1] > 0.0 { [p[0] + 0.3, p[1] + 0.2, p[2]] } else { p }), ..*f }).collect();
        let vertices: Vec<Vertex> = drawn.iter().zip(&posed).flat_map(|(_, f)| f.at.map(|p| Vertex { x: 100.0 * p[0] + 300.0, y: 100.0 * p[1] + 300.0, z: p[2] + 2.0, ..vertices[0] })).collect();
        let (v, i) = smooth(&posed, &drawn, &vertices, &Transform::IDENTITY, false, s, Some(&layout), None).expect("smoothed");
        let bits = |x: &Vertex| [x.x.to_bits(), x.y.to_bits(), x.z.to_bits()];
        let mut edges: std::collections::HashMap<([u32; 3], [u32; 3]), u32> = std::collections::HashMap::new();
        for t in i.chunks_exact(3) {
            for k in 0..3 {
                let (a, b) = (bits(&v[t[k] as usize]), bits(&v[t[(k + 1) % 3] as usize]));
                if a != b {
                    *edges.entry((a.min(b), a.max(b))).or_default() += 1;
                }
            }
        }
        assert_eq!(edges.values().filter(|&&n| n != 2).count(), 0);
        // And the same as a layout worked out for this pose (the cube's edges stay sharp).
        let (w, j) = smooth(&posed, &drawn, &vertices, &Transform::IDENTITY, false, s, None, None).expect("smoothed");
        assert_eq!(v.len(), w.len());
        assert_eq!(i, j);
    }

    #[test]
    fn smooth_shading_has_no_steps() {
        let (faces, mut vertices, drawn) = cube_draw();
        // Each side its own shade, as the game lights a box.
        let shades = [0xff20_4060u32, 0xff80_a0c0, 0xff10_f010, 0xfff0_1010, 0xff60_6060, 0xffc0_c0c0];
        for (t, d) in drawn.iter().enumerate() {
            for &i in d {
                vertices[i as usize].diffuse = shades[t / 2];
            }
        }
        for level in [2, 3, 5] {
            let s = Settings { level, crease_cos: 60f32.to_radians().cos(), round: 0.2, corner: 1.0, band_step: 30.0, detail: 0.0, fill: 1.0, shading: true };
            let (v, _) = smooth(&faces, &drawn, &vertices, &Transform::IDENTITY, false, s, None, None).expect("smoothed");
            // Vertices in the same place (two faces' halves of a band meeting, fans) have the same
            // colour, within rounding.
            let mut at: std::collections::HashMap<[u32; 3], u32> = std::collections::HashMap::new();
            for x in &v {
                let c = *at.entry([x.x.to_bits(), x.y.to_bits(), x.z.to_bits()]).or_insert(x.diffuse);
                let most = (0..4).map(|i| (((c >> (8 * i)) & 0xff) as i32 - ((x.diffuse >> (8 * i)) & 0xff) as i32).abs()).max().unwrap();
                assert!(most <= 1, "level {level}: {c:08x} and {:08x} at ({}, {}, {})", x.diffuse, x.x, x.y, x.z);
            }
            // The middle of each side keeps its own shade.
            for shade in shades {
                assert!(v.iter().any(|x| x.diffuse == shade), "level {level}: {shade:08x} gone");
            }
        }
    }

    #[test]
    fn a_cut_draw_with_one_triangle_per_face_is_not_taken() {
        // The cube drawn indexed: vertex v (here its corner's position) at index v.
        let mut faces = cube();
        for f in &mut faces {
            f.vertex = f.position;
        }
        let whole = |f: &Face| f.position.map(|p| p as u16);
        let all = |v: u32| (v < 8).then_some(v as u16);
        let straight: Vec<u16> = faces.iter().flat_map(whole).collect();
        assert!(one_per_face(&faces, &straight, all));
        // Corner 7 beyond the screen's edge: the faces at it are clipped, each drawn as a fan of
        // new vertices, here as many triangles as were left out. The count still matches, the
        // triangles do not.
        let cut = |v: u32| (v < 7).then_some(v as u16);
        let at_7 = faces.iter().filter(|f| f.position.contains(&7)).count();
        let mut clipped: Vec<u16> = faces.iter().filter(|f| !f.position.contains(&7)).flat_map(whole).collect();
        clipped.extend((0..3 * at_7 as u16).map(|i| 8 + i));
        assert_eq!(clipped.len(), straight.len());
        assert!(!one_per_face(&faces, &clipped, cut));
    }

    #[test]
    fn a_part_past_the_near_or_far_plane_is_left_to_the_game() {
        // The cube, a tenth its size, its middle at camera z -0.5: from -0.6 to -0.4.
        let at = |z: f32| Transform { a: [0.1, 0.0, 0.0, 0.0, 0.1, 0.0, 0.0, 0.0, 0.1], ta: [0.0, 0.0, z], ..Transform::IDENTITY };
        assert!(between_planes(&cube(), &at(-0.5), -0.1));
        assert!(!between_planes(&cube(), &at(-0.15), -0.1));
        assert!(!between_planes(&cube(), &at(0.5), -0.1));
        assert!(!between_planes(&cube(), &at(-0.95), -0.1));
    }
}
