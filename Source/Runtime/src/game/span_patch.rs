//! span_patch.rs: the Software Renderer's translucent lit spans get their own patcher.
//!
//! **The original's bug** (Runtime/Direct3D.md, "Software Renderer: the wrong span patch"):
//! `draw_triangle_spans` (f_0043ca40) patches a copied span routine with per-triangle
//! values (copied_code.c) and then draws with it. Its single-level texture branch has a slip
//! (`software::SPAN_PATCH_SLIP`): for a lit, textured, stippled (translucent) triangle without
//! depth test or depth write it applies `patch_span_lit_ztest_stipple` (f_0043d880, the patcher
//! of the lit, z-tested, stippled span routine) to the copy of the lit, stippled routine without
//! z, then draws it with f_0043a550. The mip-mapped branch does it right
//! (`patch_span_lit_stipple`, f_0043d8d0). The wrong patcher writes six values at its own
//! routine's offsets, four of them onto opcodes: on Windows the copy is corrupted for good. Here
//! the safety check in `rt_copied_code` would stop the program at the draw.
//!
//! **The hook** (on f_0043d880): called from the slip, it runs `patch_span_lit_stipple` with the
//! same six arguments instead (both take the buffer, frame, z buffer, texture, light table and
//! texture size bits, in that order) and returns as the original. Every other call is the
//! original's. `--no-span-patch` turns the hook off.

use bridge::software::{SPAN_PATCH_SLIP, patch_span_lit_stipple};
use bridge::{Caller, Flow, caller};
use std::sync::atomic::{AtomicBool, Ordering};

/// The first use is logged once.
static SEEN: AtomicBool = AtomicBool::new(false);

/// Whether a call from `from` is the slip and the fix applies.
fn applies(from: Caller, original: bool) -> bool {
    from == SPAN_PATCH_SLIP && !original
}

/// Hook on `patch_span_lit_ztest_stipple`: from the slip, the right patcher runs instead.
pub fn patch(copy: u32, frame: u32, z_buffer: u32, texture: u32, light_table: u32, size_shift: u32) -> Flow {
    if !applies(caller(), crate::state().original_span_patch) {
        return Flow::RunOriginal;
    }
    if !SEEN.swap(true, Ordering::Relaxed) {
        eprintln!("gorky17: span patch: the slip ({SPAN_PATCH_SLIP:x}) patches its copy with its own patcher (first time)");
    }
    patch_span_lit_stipple(copy, frame, z_buffer, texture, light_table, size_shift);
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bridge::software::SPAN_PATCH_RIGHT;

    #[test]
    fn only_the_slip_is_redirected() {
        assert!(applies(SPAN_PATCH_SLIP, false));
        assert!(!applies(SPAN_PATCH_SLIP, true));
        // The patcher's own two calls keep it.
        for right in SPAN_PATCH_RIGHT {
            assert!(!applies(right, false));
        }
    }
}
