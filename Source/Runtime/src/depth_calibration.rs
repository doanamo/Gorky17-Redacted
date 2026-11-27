//! depth_calibration.rs: the game's Z-buffer measurement, answered as a 640×480 Z-buffer would.
//!
//! `measure_zbuffer_depths` (f_0040bba0, cdecl, 6 argument words: the table 0x571764, two
//! doubles, a flag) runs while a location loads (`f_0041cc70`, `f_0041dca0`). With Direct3D it
//! draws 256×256 one-pixel triangles at known depths and reads the Z-buffer back into a table;
//! the game writes the backgrounds' depths through that table every frame, and the 3D
//! characters are hidden behind scenery by the depth test against them.
//!
//! **The hook** (`replace`): direct3d.rs keeps an exact 640×480 Z-buffer while the original
//! runs (`Renderer::exact_depth`), so the table is the one the original's Z-buffer gave, at
//! any window size. Without it the table depended on how the twins' pixels fell on the tiny
//! triangles, and at many sizes characters showed in front of walls (RUNTIME.md,
//! "Characters behind scenery: the Z-buffer calibration").

use bridge::raw::{Cpu, rd32};
use std::sync::atomic::{AtomicBool, Ordering};

const MEASURE: u32 = 0x0040_bba0;
const ARGUMENT_WORDS: u32 = 6;

/// Inside our call of the original: the hook lets it run.
static MEASURING: AtomicBool = AtomicBool::new(false);

/// `measure_zbuffer_depths` has been called. True: done here (through the original).
pub fn measure(c: &mut Cpu) -> bool {
    if MEASURING.load(Ordering::Relaxed) || crate::state().ddraw.metal.is_none() {
        return false;
    }
    let args: Vec<u32> = (1..=ARGUMENT_WORDS).map(|i| rd32(c.esp + 4 * i)).collect();
    crate::shadow_map::new_location();
    if crate::state().log_shadow {
        // The shadow map study: the table's scale and offset (Z = A · value / 65536 + B).
        let double = |lo: u32, hi: u32| f64::from_bits((hi as u64) << 32 | lo as u64);
        eprintln!("gorky17: shadow: depth table A {} B {}", double(args[1], args[2]), double(args[3], args[4]));
    }
    exact(true);
    MEASURING.store(true, Ordering::Relaxed);
    let result = bridge::raw::call_guest(c, MEASURE, &args);
    MEASURING.store(false, Ordering::Relaxed);
    exact(false);
    c.eax = result;
    c.esp += 4; // cdecl: the caller removes the arguments
    true
}

fn exact(on: bool) {
    if let Some(r) = crate::state().ddraw.metal.as_mut() {
        r.exact_depth(on);
    }
}
