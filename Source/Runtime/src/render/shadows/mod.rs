//! The shadows on the Direct3D path: shadow maps from the light (`map`), their soft edge growing
//! with distance (`penumbra`), and the game's own shadows at a higher resolution (`resolution`).

// Unsafe: Metal (objc2 bindings), and its buffers' contents.
#[allow(unsafe_code)]
pub mod map;
pub mod penumbra;
pub mod resolution;
