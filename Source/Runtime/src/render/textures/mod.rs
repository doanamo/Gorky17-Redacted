//! Textures on the Direct3D path: the game's textures upscaled by MetalFX (`upscale`) and the
//! facing arrows' new texture (`arrow`).

// Unsafe: Metal and MetalFX (objc2 bindings).
#[allow(unsafe_code)]
pub mod upscale;
pub mod arrow;
