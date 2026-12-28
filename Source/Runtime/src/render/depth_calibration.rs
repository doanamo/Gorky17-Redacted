//! depth_calibration.rs: the game's Z-buffer measurement, answered as a 640×480 Z-buffer would.
//!
//! `measure_zbuffer_depths` (f_0040bba0: the table, two doubles, a flag) runs while a location loads (`f_0041cc70`, `f_0041dca0`). With Direct3D it
//! draws 256×256 one-pixel triangles at known depths and reads the Z-buffer back into a table;
//! the game writes the backgrounds' depths through that table every frame, and the 3D
//! characters are hidden behind scenery by the depth test against them.
//!
//! **The hook** (`replace`): render/renderer.rs keeps an exact 640×480 Z-buffer while the original
//! runs (`Renderer::exact_depth`), so the table is the one the original's Z-buffer gave, at
//! any window size. Without it the table depended on how the twins' pixels fell on the tiny
//! triangles, and at many sizes characters showed in front of walls (Runtime/Direct3D.md,
//! "Characters behind scenery: the Z-buffer calibration").

use bridge::Flow;
use bridge::renderer::measure_zbuffer_depths;

/// Hook on `measure_zbuffer_depths`: the original, with the exact Z-buffer on (render/renderer.rs).
pub fn measure(table: u32, scale_low: u32, scale_high: u32, offset_low: u32, offset_high: u32, last: u32) -> Flow<u32> {
    // The original's look measures its own table for this location when it next draws.
    crate::render::original_look::new_depth_table([table, scale_low, scale_high, offset_low, offset_high, last]);
    if crate::state().ddraw.metal.is_none() {
        return Flow::RunOriginal;
    }
    crate::render::shadows::map::new_location();
    crate::render::shadows::penumbra::new_location();
    crate::render::scenery_light::new_location();
    crate::render::fire::new_location();
    crate::render::scorch::new_location();
    crate::render::blood::new_location();
    crate::render::models::new_location();
    if crate::state().log_shadow {
        // The shadow map study: the table's scale and offset (Z = A · value / 65536 + B).
        let double = |lo: u32, hi: u32| f64::from_bits((hi as u64) << 32 | lo as u64);
        eprintln!("gorky17: shadow: depth table A {} B {}", double(scale_low, scale_high), double(offset_low, offset_high));
    }
    exact(true);
    let result = measure_zbuffer_depths::original(table, scale_low, scale_high, offset_low, offset_high, last);
    exact(false);
    Flow::Done(result)
}

fn exact(on: bool) {
    if let Some(r) = crate::state().ddraw.metal.as_mut() {
        r.exact_depth(on);
    }
}
