//! span_patch.rs: the Software Renderer's translucent lit spans get their own patcher.
//!
//! **The original's bug** (TODO.md, original-game bug 2; RUNTIME.md, "Wrong span routine
//! patched"): `draw_triangle_spans` (f_0043ca40) patches a copied span routine with per-triangle
//! values (copied_code.c) and then draws with it. Its single-level texture branch has a slip at
//! 0x43d506: for a lit, textured, stippled (translucent) triangle without depth test or depth
//! write it applies `patch_span_lit_ztest_stipple` (f_0043d880, 0x43bd00's patcher) to the copy
//! of 0x43be40 at [0x63e0c0], then draws it with f_0043a550. The mip-mapped branch does it right
//! (0x43d07b: `patch_span_lit_stipple`, f_0043d8d0). The wrong patcher writes six values at
//! 0x43bd00's offsets, four of them onto opcodes: on Windows the copy is corrupted for good. Here
//! the safety check in `rt_copied_code` would stop the program at the draw.
//!
//! **The hook** (`replace` on f_0043d880): called from 0x43d506 (return address 0x43d50b), it
//! runs `patch_span_lit_stipple` with the same six arguments instead (both take the buffer, frame,
//! z buffer, texture, light table and texture size bits, in that order) and returns as the cdecl
//! original. Every other call is the original's. `--original-span-patch` turns the hook off.

use crate::call_guest;
use crate::cpu::{Cpu, rd32};
use std::sync::atomic::{AtomicBool, Ordering};

/// `patch_span_lit_ztest_stipple`, the patcher the slip calls.
pub const PATCH_LIT_ZTEST_STIPPLE: u32 = 0x0043_d880;
/// `patch_span_lit_stipple`, the one it means.
const PATCH_LIT_STIPPLE: u32 = 0x0043_d8d0;
/// The return address of the call at 0x43d506.
const SLIP_RETURN: u32 = 0x0043_d50b;

/// The first use is logged once.
static SEEN: AtomicBool = AtomicBool::new(false);

/// Whether a call from `return_address` is the slip and the fix applies.
fn applies(return_address: u32, original: bool) -> bool {
    return_address == SLIP_RETURN && !original
}

/// `patch_span_lit_ztest_stipple` has been called. True: the right patcher ran instead.
pub fn patch(c: &mut Cpu) -> bool {
    if !applies(rd32(c.esp), crate::state().original_span_patch) {
        return false;
    }
    let args: Vec<u32> = (1..=6).map(|n| rd32(c.esp + 4 * n)).collect();
    if !SEEN.swap(true, Ordering::Relaxed) {
        eprintln!("gorky17: span patch: 0x43d506 patches the copy of 0x43be40 with its own patcher (first time)");
    }
    call_guest(c, PATCH_LIT_STIPPLE, &args);
    c.esp += 4; // cdecl: the caller removes the arguments
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_slip_is_redirected() {
        assert!(applies(SLIP_RETURN, false));
        assert!(!applies(SLIP_RETURN, true));
        // The two right calls of this patcher (0x43cfc3, 0x43d453) keep it.
        assert!(!applies(0x0043_cfc8, false));
        assert!(!applies(0x0043_d458, false));
    }
}
