//! 3D models: the view, transforms, meshes and their faces, animation.

game_functions! {
    /// Sets the 3D view from a frustum (cdecl: left, right, bottom, top, near, far, eye pointer); draw_main_menu's background: x -320..320, y -240..240, eye at z 800.
    guess 0x0044_16e0 untyped set_view_frustum;
    /// Gives pointers to the current world-to-camera 3x3 matrix (0x648b50) and translation (0x648b40).
    guess 0x0044_3710 untyped view_matrix_pointers;
    /// Gives pointers to the current mesh-to-world 3x3 matrix (0x648c30) and translation (0x648c20).
    guess 0x0044_3750 untyped model_matrix_pointers;
    /// Draws a mesh part's faces that face the camera (eye . normal (+ d with perspective, 0x642674) <= 0; eye at [0x642618]): indices to 0x63e0e8, vertices transformed on demand.
    guess 0x0044_6f20 untyped mesh_faces_a;
    /// mesh_faces_a with clipping: each face's corners get outcodes against the six view planes (0x64259c, 4 floats each); faces wholly outside one are left out, faces across one are clipped (polygon_clip_plane) and drawn as fans with new vertices.
    guess 0x0044_7460 untyped mesh_faces_b;
    /// Clips a face's linked vertex list against one view plane for mesh_faces_b, making new vertices on it; 0 when nothing is left.
    guess 0x0044_90f0 untyped polygon_clip_plane;
    /// Draws an object's mesh parts (mesh_part_draw); in the shadow pass (0x571701 set) registers it as a caster instead (shadow_project_caster).
    guess 0x0044_d310 untyped object_draw;
    /// Sets the world transform for the next model from a position (float[3]), an angle and a scale, through the camera's rotation (0x6b6b18) and offset.
    guess 0x0044_f260 untyped set_model_transform;
    /// Sets the world transform for the next model from a position (float[3] pointer), a 3x3 rotation matrix and a scale, through the camera; hooked (effects.rs blends the position between ticks).
    guess 0x0044_f400 untyped model_transform_matrix;
    /// Sets a model's pose between two keyframes by the fraction since the tick (mode 1), or from the pose at an animation change to the new first keyframe (mode 2, +0x1c start and +0x20 step): 3D animation is smooth at any frame rate.
    sure 0x0044_fdc0 untyped animation_blend;
    /// Draws one mesh part: mesh_faces_a or mesh_faces_b (by a flag) with the part's face list (+0x7c), face count (+0x24) and a vertex callback.
    guess 0x004c_65c0 untyped mesh_part_draw;
}
