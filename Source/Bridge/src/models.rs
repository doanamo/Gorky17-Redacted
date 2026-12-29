//! 3D models: the view, transforms, meshes and their faces, animation.

use crate::world::Point;
use crate::{Caller, GameStr, Var};
use crate::value::fixed;
use bridge_macros::{game_function, game_struct};

/// A 3 x 3 matrix (rows of three floats).
#[game_struct]
pub struct Matrix3 {
    #[at(0x0)]
    element: [f32],
}

impl Matrix3 {
    /// Its nine values, row by row.
    pub fn values(self) -> [f32; 9] {
        std::array::from_fn(|i| self.element(i as u32).get())
    }
}

/// A transform as the game keeps it: a translation, then (16 bytes on) a 3 x 3 matrix;
/// p' = matrix · p + translation.
#[game_struct]
pub struct Transform {
    #[at(0x0, inline)]
    translation: Point,
    #[at(0x10, inline)]
    matrix: Matrix3,
}

/// World to camera (view_matrix_pointers gives it): with MESH_TRANSFORM, a mesh's point in
/// camera space is VIEW_TRANSFORM (MESH_TRANSFORM (p)).
pub const VIEW_TRANSFORM: Transform = Transform(fixed(0x0064_8b40));
/// The world as scripts and characters have it (x, y the ground, z up) to the space the view is
/// set in (y up), set by camera_build_projection.
pub const WORLD_TRANSFORM: Transform = Transform(fixed(0x006b_6b08));
/// The mesh being drawn to the world (model_matrix_pointers gives it).
pub const MESH_TRANSFORM: Transform = Transform(fixed(0x0064_8c20));
/// What shadow_project_caster leaves for the caster: its box's space to camera space.
pub const CASTER_TRANSFORM: Transform = Transform(fixed(0x0056_f2a0));
/// shadow_project_caster's light into the caster's box space: the matrix and the translation behind these pointers.
pub const CASTER_LIGHT_MATRIX: Var<Option<Matrix3>> = Var::at(0x0056_f2e0);
pub const CASTER_LIGHT_TRANSLATION: Var<Option<Point>> = Var::at(0x0056_f2dc);
/// The camera is a perspective one (battles: a screen point is x · PERSPECTIVE_SCALE / z); else orthographic (walking).
pub const PERSPECTIVE: Var<bool> = Var::at(0x005a_5b80);
pub const PERSPECTIVE_SCALE: Var<f32> = Var::at(0x0050_8558);

/// The near plane's z in camera space, where a point in view has a z from FAR_Z up to this: below 0 with the perspective camera (and MESH_EYE_IS_POINT set), 0 with the orthographic one.
pub const NEAR_Z: Var<f64> = Var::at(0x0052_38b8);
/// The far plane's z in camera space (the viewport setup, f_00441c50, puts the far corners there).
pub const FAR_Z: f32 = -1.0;

/// The eye in the model space of the mesh being drawn (the cull test of mesh_faces_a and mesh_faces_b).
pub const MESH_EYE: Var<Option<Point>> = Var::at(0x0064_2618);
/// The eye is a point (the perspective camera: the cull test adds a face's d); else a direction.
pub const MESH_EYE_IS_POINT: Var<bool> = Var::at(0x0064_2674);

/// A face of a mesh part.
#[game_struct]
pub struct MeshFace {
    /// Its plane: the normal and d. The game draws the face when eye · normal (+ d with the eye a point) is at most 0.
    #[at(0x0, inline)]
    normal: Point,
    #[at(0xc)]
    d: f32,
    /// Its three corners.
    #[at(0x10)]
    vertex: [Option<MeshVertex>],
}

/// The faces mesh_faces_a and mesh_faces_b are given.
#[game_struct]
pub struct MeshFaces {
    #[at(0x0, stride = 0x20)]
    face: [MeshFace],
}

/// A corner of a mesh face.
#[game_struct]
pub struct MeshVertex {
    /// Its position in model space.
    #[at(0x0)]
    position: Option<Point>,
    /// Its position's number in the part (shared by the corners at one point).
    #[at(0x8)]
    position_index: u32,
    /// Its number in the part: the draw's vertex cache is keyed by it.
    #[at(0xc)]
    index: u32,
    /// Its texture coordinates.
    #[at(0x10)]
    u: f32,
    #[at(0x14)]
    v: f32,
}

/// The draw in progress's number: a vertex cache entry is valid when its stamp is this.
pub const DRAW_NUMBER: Var<u32> = Var::at(0x0064_2614);

/// The draw's vertex cache, filled by the mesh routines' vertex callback: per vertex index (MeshVertex::index) a stamp and the drawn vertex's index.
#[game_struct]
pub struct VertexCache {
    #[at(0x0, stride = 8)]
    entry: [VertexCacheEntry],
}

#[game_struct]
pub struct VertexCacheEntry {
    #[at(0x0)]
    stamp: u32,
    #[at(0x4)]
    index: u32,
}

pub const VERTEX_CACHE: VertexCache = VertexCache(fixed(0x0064_ac70));
/// The most vertex indices the cache is taken to hold.
pub const VERTEX_CACHE_SIZE: u32 = 0x10_0000;

/// Whether an indexed draw's index list (its address, as the Direct3D call gets it) is the one mesh_faces_a and mesh_faces_b fill with a part's visible faces (0x63e0e8).
pub fn is_mesh_index_list(address: u32) -> bool {
    address == 0x0063_e0e8
}

/// Whether a call of mesh_faces_a or mesh_faces_b comes from mesh_part_draw (f_004c65c0 up to its `ret` at 0x4c66d9): an object's own parts, through object_draw. Eleven other routines (enemy attack effects, the facing arrows) call them for meshes of their own.
pub fn is_mesh_part_draw(from: Caller) -> bool {
    (0x004c_65c0..0x004c_66da).contains(&from.0)
}

/// A model: its name first, then its parts.
#[game_struct]
pub struct Model {
    #[at(0x20)]
    part_count: u32,
    #[at(0x24)]
    parts: Option<ModelParts>,
    /// How it is put into its object's space (`f_0044c060`, for `object_draw`): turned by these
    /// angles, moved by `offset` and made `size` times as large.
    #[at(0x28, inline)]
    offset: Point,
    #[at(0x34)]
    turned_x: f32,
    #[at(0x38)]
    turned_y: f32,
    #[at(0x3c)]
    turned_z: f32,
    #[at(0x5c)]
    size: f32,
}

impl Model {
    /// Its name (the model begins with it).
    pub fn name(self) -> GameStr {
        GameStr(self.0)
    }
}

/// A model's parts.
#[game_struct]
pub struct ModelParts {
    #[at(0x0, stride = 0x88)]
    part: [ModelPart],
}

/// A part of a model (a mesh).
#[game_struct]
pub struct ModelPart {
    #[at(0x20)]
    point_count: u32,
    /// Per point (`MeshVertex::position_index`), which of `weights` are its.
    #[at(0x28)]
    ranges: Option<WeightRanges>,
    /// The bones that move its points, for all of them (`mesh_part_pose`, before the part is
    /// drawn).
    #[at(0x2c)]
    weights: Option<BoneWeights>,
    /// Its points as modelled, before any bone moves them; the game never changes them.
    #[at(0x30)]
    rest: Option<RestPoints>,
}

#[game_struct]
pub struct RestPoints {
    #[at(0x0, stride = 0xc)]
    point: [Point],
}

/// The part `mesh_part_draw` draws.
pub const DRAWN_PART: Var<Option<ModelPart>> = Var::at(0x0069_8284);

#[game_struct]
pub struct WeightRanges {
    #[at(0x0, stride = 8)]
    range: [WeightRange],
}

/// The weights of a point: from `first` up to, not including, `end`.
#[game_struct]
pub struct WeightRange {
    #[at(0x0)]
    first: u16,
    #[at(0x2)]
    end: u16,
    /// The share of its place as modelled that no bone moves.
    #[at(0x4)]
    own_share: f32,
}

#[game_struct]
pub struct BoneWeights {
    #[at(0x0, stride = 8)]
    weight: [BoneWeight],
}

/// How far a bone (its number in the pose) moves a point: 1 for wholly.
#[game_struct]
pub struct BoneWeight {
    #[at(0x0)]
    bone: u32,
    #[at(0x4)]
    share: f32,
}

impl ModelPart {
    /// Its name (the part begins with it; e.g. Sullivan's `czapka_brk4`, his cap).
    pub fn name(self) -> GameStr {
        GameStr(self.0)
    }
}

/// Sets the 3D view from a frustum (cdecl: left, right, bottom, top, near, far, eye pointer); draw_main_menu's background: x -320..320, y -240..240, eye at z 800.
#[game_function(0x0044_16e0, cdecl, guess, hook = replace)]
pub fn set_view_frustum(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32, eye: Option<Point>);

/// Gives pointers to the current world-to-camera 3x3 matrix (0x648b50) and translation (0x648b40).
#[game_function(0x0044_3710, untyped, guess)]
pub fn view_matrix_pointers();

/// Gives pointers to the current mesh-to-world 3x3 matrix (0x648c30) and translation (0x648c20).
#[game_function(0x0044_3750, untyped, guess)]
pub fn model_matrix_pointers();

/// Where a box of the model being drawn (its min and max, in model space) lies in the view: -1 outside it, 0 across one of its planes, 1 inside. object_draw asks it for the pose's box and mesh_part_draw for the part's; both draw nothing at -1, and at 0 the part's faces are cut at the planes (mesh_faces_b). In the shadow pass object_draw asks too, before it registers a caster.
#[game_function(0x0044_3790, cdecl, sure, hook = replace)]
pub fn box_in_view(min: Option<Point>, max: Option<Point>) -> i32;

/// Draws a mesh part's faces that face the camera (eye . normal (+ d with perspective, 0x642674) <= 0; eye at [0x642618]): indices to 0x63e0e8, vertices transformed on demand.
#[game_function(0x0044_6f20, cdecl, guess, hook = replace)]
pub fn mesh_faces_a(faces: Option<MeshFaces>, count: i32, vertex_callback: u32);

/// mesh_faces_a with clipping: each face's corners get outcodes against the six view planes (0x64259c, 4 floats each); faces wholly outside one are left out, faces across one are clipped (polygon_clip_plane) and drawn as fans with new vertices.
#[game_function(0x0044_7460, cdecl, guess, hook = replace)]
pub fn mesh_faces_b(faces: Option<MeshFaces>, count: i32, vertex_callback: u32);

/// Clips a face's linked vertex list against one view plane for mesh_faces_b, making new vertices on it; 0 when nothing is left.
#[game_function(0x0044_90f0, untyped, guess)]
pub fn polygon_clip_plane();

/// Non-zero during the shadow pass, when object_draw registers shadow casters instead of drawing.
pub const SHADOW_PASS: Var<u8> = Var::at(0x0057_1701);

/// Draws an object's mesh parts, each posed (mesh_part_pose) and then drawn (mesh_part_draw); in the shadow pass (SHADOW_PASS set) registers it as a caster instead (shadow_project_caster). Its arguments: the animation player (none for a model without animation), the number of the pose's box (-1: none), a flag not known, the first and the last part to draw.
#[game_function(0x0044_d310, thiscall, guess, hook = replace)]
pub fn object_draw(this: Model, player: Option<AnimationPlayer>, pose_box: i32, flag: u32, first_part: i32, last_part: i32);

/// Sets the world transform for the next model from a position (float[3]), an angle and a scale, through the camera's rotation (0x6b6b18) and offset.
#[game_function(0x0044_f260, cdecl, guess, hook = replace)]
pub fn set_model_transform(point: Option<Point>, angle: f32, scale: f32);

/// Sets the world transform for the next model from a position (float[3] pointer), a 3x3 rotation matrix and a scale, through the camera; hooked (effects.rs blends the position between ticks).
#[game_function(0x0044_f400, cdecl, guess, hook = replace)]
pub fn model_transform_matrix(point: Option<Point>, matrix: u32, scale: f32);

/// A pose: where each of a model's bones is, by the numbers `BoneWeight::bone` gives.
#[game_struct]
pub struct Pose {
    #[at(0x0, stride = 0x30)]
    bone: [PoseBone],
}

/// A bone in a pose: it moves a point p to p · matrix + shift (the point as a row, so its x goes
/// with the matrix's first three numbers).
#[game_struct]
pub struct PoseBone {
    #[at(0x0, inline)]
    matrix: Matrix3,
    #[at(0x24, inline)]
    shift: Point,
}

/// A model's animations with their poses.
#[game_struct]
pub struct AnimationSet {
    /// The poses of all its frames, one after the other.
    #[at(0x0)]
    poses: u32,
    /// Its animations' records, one after the other.
    #[at(0x4)]
    animations: u32,
    /// How many bones each pose has.
    #[at(0x8)]
    bone_count: u32,
    #[at(0x10)]
    animation_count: i32,
}

/// `AnimationPlayer::blending`: between two keyframes, by the time since the tick.
pub const BLEND_KEYFRAMES: u8 = 1;
/// `AnimationPlayer::blending`: from the pose at a change of animation into the new one's first.
pub const BLEND_INTO_NEW: u8 = 2;

/// A model's animation player (15 words: a character's body has one, `Character::animation`,
/// and each attachment one): the animation of the model's set it plays and its frame.
/// `animation_player_tick` moves it a frame a tick (one frame per tick, whatever the `.ani`
/// file's speed), playing the animation's sounds as their frames come; at the last frame it
/// stops, or starts again when looping (+0x18). Its pose is blended between ticks
/// (`animation_blend`).
#[game_struct]
pub struct AnimationPlayer {
    #[at(0x0)]
    set: Option<AnimationSet>,
    /// The pose the model is drawn in (bone data): a keyframe's, or the blend `animation_blend`
    /// writes. Only that blend sets it, and only when the model is drawn and not held, so a model
    /// off screen keeps the pose of its last drawing.
    #[at(0x4)]
    pose: Option<Pose>,
    /// The pose it blends from: a keyframe's or, at a change of animation, one of `buffer`.
    #[at(0x8)]
    from_pose: Option<Pose>,
    /// The keyframe pose it blends towards (the pose of `frame`); while held, `animation_player_tick`
    /// makes it the pose blended from too.
    #[at(0xc)]
    next_pose: Option<Pose>,
    /// Its own two poses to write to: `animation_blend` writes the first, or the second while
    /// `from_pose` is the first.
    #[at(0x10)]
    buffer: [Option<Pose>],
    /// What the pose drawn is blended from: `BLEND_KEYFRAMES`, `BLEND_INTO_NEW`, else nothing (it
    /// is the keyframe's).
    #[at(0x19)]
    blending: u8,
    /// In `BLEND_INTO_NEW`: how far the blend was at the tick (from below 0 to 1), and what a
    /// tick adds.
    #[at(0x1c)]
    blend_start: f32,
    #[at(0x20)]
    blend_step: f32,
    /// The frame it shows (a frame number of the whole set, from the animation's `first_frame`
    /// to its `last_frame`).
    #[at(0x24)]
    frame: i32,
    /// Non-zero: it plays from the last frame to the first.
    #[at(0x28)]
    backwards: u32,
    /// The animation it plays (set by `animation_player_set`).
    #[at(0x2c)]
    animation: Option<Animation>,
    /// Non-zero: `animation_player_tick` plays none of the animation's sounds.
    #[at(0x30)]
    silent: u32,
    /// Non-zero: held, `animation_player_tick` keeps the pose and moves no frame (no sound
    /// plays). `fighter_update` sets a fighter body's to whether it is frozen before each
    /// `character_update`.
    #[at(0x34)]
    held: u32,
}

impl Pose {
    /// Its first `bones` bones as numbers: each its matrix, then its shift.
    pub fn numbers(self, bones: u32) -> Vec<f32> {
        (0..bones * 12).map(|i| f32::from_bits(crate::machine::rd32(self.0.get() + 4 * i))).collect()
    }
    /// Writes them.
    pub fn set_numbers(self, numbers: &[f32]) {
        for (i, number) in numbers.iter().enumerate() {
            crate::machine::wr32(self.0.get() + 4 * i as u32, number.to_bits());
        }
    }
}

impl Animation {
    /// Its name (the animation begins with it).
    pub fn name(self) -> GameStr {
        GameStr(self.0)
    }
}

impl AnimationSet {
    /// Its animation of that name, found as `animation_player_set` finds it.
    pub fn named(self, name: GameStr) -> Option<Animation> {
        let (first, name) = (self.animations().get(), name.to_bytes());
        let mut all = (0..self.animation_count().get().max(0) as u32).filter(|_| first != 0).map(|i| Animation(fixed(first + i * 0x44)));
        all.find(|animation| animation.name().to_bytes().eq_ignore_ascii_case(&name))
    }
    /// The pose of a frame (its number in the whole set).
    pub fn frame(self, frame: i32) -> Option<Pose> {
        let poses = self.poses().get();
        (poses != 0 && frame >= 0).then(|| Pose(fixed(poses + frame as u32 * self.bone_count().get() * 0x30)))
    }
}

impl AnimationPlayer {
    /// The one of its two poses that it doesn't blend from.
    pub fn free_pose(self) -> Option<Pose> {
        let first = self.buffer(0).get_checked();
        if first == self.from_pose().get() { self.buffer(1).get_checked() } else { first }
    }
    /// In `BLEND_INTO_NEW`: how far the blend is at a fraction of the tick, as `animation_blend`
    /// has it.
    pub fn blend(self, fraction: f32) -> f32 {
        (self.blend_start().get() + self.blend_step().get() * fraction).min(1.0)
    }
}

/// One animation of a model's set (0x44 bytes, read from the model's `.ani` file, `Datamine.md`):
/// its frames and the sounds played at given frames.
#[game_struct]
pub struct Animation {
    #[at(0x20)]
    first_frame: i32,
    #[at(0x24)]
    last_frame: i32,
    #[at(0x2c)]
    sound_count: i32,
    #[at(0x30)]
    sounds: Option<AnimationSounds>,
}

/// An animation's sounds: `sound_count` records 0x4c bytes apart.
#[game_struct]
pub struct AnimationSounds {
    #[at(0x0, stride = 0x4c)]
    sound: [AnimationSound],
}

/// One sound of an animation: its file name (at +0) and the frame it plays at.
#[game_struct]
pub struct AnimationSound {
    #[at(0x40)]
    frame: i32,
}

impl AnimationSound {
    /// Its file name (the sound begins with it).
    pub fn name(self) -> GameStr {
        GameStr(self.0)
    }
}

/// Sets an animation player's animation by name (thiscall on the player: name, loop, at once,
/// backwards, blend ticks, no sounds): found among the model's set, it starts at its first frame
/// (its last backwards), blended in from the current pose unless at once; false when the set has
/// no such name.
#[game_function(0x0044_f910, untyped, sure)]
pub fn animation_player_set();

/// Thiscall on a model's animation player, (the sounds' world point): one tick of its animation
/// (`AnimationPlayer`): nothing while held, the blend into a new animation, else the sounds of
/// the frame (one of each sound's variants, chosen with rand: `ANIMATION_SOUND_RAND`) and
/// the next frame; true on the tick its animation ends. Characters' ticks and two others call it.
#[game_function(0x0044_fae0, thiscall, sure)]
pub fn animation_player_tick(this: AnimationPlayer, sounds_at: Point) -> u32;

/// rand's call in animation_player_tick: which variant of a frame's sound plays; cosmetic, made
/// as often as animations play their sounds (as `ANIMATION_PICK_RAND`).
pub const ANIMATION_SOUND_RAND: crate::Caller = crate::Caller(0x0044_fbc3);

/// Blends two poses number by number, the matrices too (cdecl: from, to, out, how many numbers, the fraction): between two turns a bone's matrix is no pure turn. For animation_blend.
#[game_function(0x0044_fd30, untyped, sure)]
pub fn pose_blend();

/// Sets a model's pose between two keyframes by the fraction since the tick (mode 1), or from the pose at an animation change to the new first keyframe (mode 2, +0x1c start and +0x20 step): 3D animation is smooth at any frame rate.
#[game_function(0x0044_fdc0, untyped, sure)]
pub fn animation_blend();

/// Draws one mesh part: mesh_faces_a or mesh_faces_b (by a flag) with the part's face list (+0x7c), face count (+0x24) and a vertex callback.
#[game_function(0x004c_65c0, untyped, guess)]
pub fn mesh_part_draw();

/// Poses a mesh part (thiscall on the part: a pose): each point is its place as modelled times its own share plus, for each of its bones, the bone's place for it times the bone's share. Writes the posed points and the part's box, then has the normals made anew (mesh_part_normals).
#[game_function(0x004c_6750, untyped, sure)]
pub fn mesh_part_pose();

/// Works out a posed mesh part's face planes and point normals from its points.
#[game_function(0x004c_6990, untyped, guess)]
pub fn mesh_part_normals();
