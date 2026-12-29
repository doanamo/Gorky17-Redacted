//! Textures on the Direct3D path: the game's textures upscaled by MetalFX (`upscale`), the
//! facing arrows' new texture (`arrow`) and McFadden's shirt smoothed (`shirt`).

// Unsafe: Metal and MetalFX (objc2 bindings).
#[allow(unsafe_code)]
pub mod upscale;
pub mod arrow;
pub mod shirt;
