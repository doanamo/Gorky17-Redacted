//! The shadows on the Direct3D path: shadow maps from the light (`map`), where the casters stand
//! and the game's own shadows' soft edge (`penumbra`), those at a higher resolution (`resolution`), and
//! stairs and bridges (`ramps`).

// Unsafe: Metal (objc2 bindings), and its buffers' contents.
#[allow(unsafe_code)]
pub mod map;
pub mod penumbra;
pub mod ramps;
pub mod resolution;
