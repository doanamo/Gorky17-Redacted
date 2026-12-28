//! The shadows on the Direct3D path: shadow maps from the light (`map`), where the casters stand
//! and the game's own shadows' soft edge (`penumbra`), and those at a higher resolution (`resolution`).

// Unsafe: Metal (objc2 bindings), and its buffers' contents.
#[allow(unsafe_code)]
pub mod map;
pub mod penumbra;
pub mod resolution;
