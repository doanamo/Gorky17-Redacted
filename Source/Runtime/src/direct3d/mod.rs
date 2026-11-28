//! The Direct3D path: the game's Direct3D 6 drawing done by Metal (`renderer`), and what improves
//! it: the render scale, upscaled textures, sharp 3D text, smooth models, shadow maps and their
//! soft edges, the zoom, the facing arrows' texture.

// Unsafe: Metal (objc2 bindings), and vertex data handed to it as bytes.
#[allow(unsafe_code)]
pub mod renderer;
pub mod render_scale;
// Unsafe: Metal and MetalFX (objc2 bindings).
#[allow(unsafe_code)]
pub mod texture_upscale;
// Unsafe: pthread_set_qos_class_self_np for its worker thread's priority.
#[allow(unsafe_code)]
pub mod text_edges;
pub mod arrow_texture;
pub mod depth_calibration;
pub mod empty_locks;
pub mod zoom;
// Unsafe: Metal (objc2 bindings), and its buffers' contents.
#[allow(unsafe_code)]
pub mod shadow_map;
pub mod shadow_penumbra;
pub mod shadow_resolution;
pub mod smooth_models;
