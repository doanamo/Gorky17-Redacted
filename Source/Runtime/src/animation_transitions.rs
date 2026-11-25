//! animation_transitions.rs: a character's change from one animation to the next without the
//! stop at its end and the step backwards at its start.
//!
//! `animation_blend` (f_0044fdc0) sets a model's pose from two keyframes (mode 1: the fraction
//! since the tick between them) or, when the model changes animation, from its pose at the change
//! and the new animation's first keyframe (mode 2, +0x19 = 2) by `w = p7 + fraction * p8`
//! (+0x1c, +0x20: p7 grows by p8 = 1/9 a tick), with `w > 1` set to 1 and no lower limit. The
//! change takes 11 ticks: p7 runs from -p8 to 1, so the first tick has w from -p8 to 0 (the
//! pose moves a little away from the new animation) and the last, w from 1 to 1 + p8, holds the
//! new keyframe for a whole tick (two drawn frames at 60 a second), after which the animation
//! goes on from a fifth of the way to its second keyframe. On a roar (Garcia's wind-up, then the
//! same animation back to the standing pose) that showed as a frame without movement.
//!
//! **How:** `w` is stretched over the 11 ticks, `(w + p8) / (1 + 2 p8)` (0 at the first drawing
//! of the change, 1 at the first drawing of the animation), by setting the fraction the original
//! reads to the value that makes it compute that; the fraction is put back after the call.
//! `--original-transitions` turns this off.

use crate::cpu::{Cpu, rd8, rd32, wr32};
use std::sync::atomic::{AtomicBool, Ordering};

pub const ANIMATION_BLEND: u32 = 0x0044_fdc0;
/// The fraction of the time since the last tick (set by `main_loop` before each drawing).
const FRACTION: u32 = 0x0053_5958;
/// Not 0: the game draws models without blending (the first condition of `animation_blend`).
const NO_BLEND: u32 = 0x0064_e9e4;
static CALLING: AtomicBool = AtomicBool::new(false);

/// The fraction that gives the stretched weight, for a model with `p7` and `p8`; None if the
/// numbers are not a transition's.
fn stretched(p7: f32, p8: f32, fraction: f32) -> Option<f32> {
    if !(p8.is_finite() && p8 > 0.0 && p7.is_finite() && fraction.is_finite()) {
        return None;
    }
    let f = fraction.clamp(0.0, 1.0);
    let w = ((p7 + f * p8 + p8) / (1.0 + 2.0 * p8)).clamp(0.0, 1.0);
    Some((w - p7) / p8)
}

/// `animation_blend` has been called (the model in ecx). True: done here, through the original.
pub fn blend(c: &mut Cpu) -> bool {
    if crate::state().original_transitions || CALLING.load(Ordering::Relaxed) {
        return false;
    }
    let model = c.ecx;
    // The same conditions as the original's, for mode 2 with both keyframes.
    if rd32(NO_BLEND) != 0 || rd32(model + 0x34) != 0 || rd8(model + 0x19) != 2 || rd32(model + 8) == 0 || rd32(model + 12) == 0 {
        return false;
    }
    let tick = rd32(FRACTION);
    let Some(shown) = stretched(f32::from_bits(rd32(model + 0x1c)), f32::from_bits(rd32(model + 0x20)), f32::from_bits(tick)) else {
        return false;
    };
    wr32(FRACTION, shown.to_bits());
    CALLING.store(true, Ordering::Relaxed);
    c.ecx = model;
    let result = crate::call_guest(c, ANIMATION_BLEND, &[]);
    CALLING.store(false, Ordering::Relaxed);
    wr32(FRACTION, tick);
    c.eax = result;
    c.esp += 4; // fastcall without stack arguments: only the return address
    true
}

#[cfg(test)]
mod tests {
    use super::stretched;

    #[test]
    fn spans_the_whole_change() {
        let p8 = 1.0 / 9.0;
        let weight = |p7: f32, f: f32| stretched(p7, p8, f).map(|s| p7 + s * p8).unwrap();
        // The first drawing of a change is the pose at its start, the last tick's end the new keyframe.
        assert!(weight(-p8, 0.0).abs() < 1e-5);
        assert!((weight(1.0, 1.0) - 1.0).abs() < 1e-5);
        // Always rising, and never held or moving backwards, over every tick of the change.
        let mut last = -1.0;
        for tick in 0..11 {
            for f in [0.0, 0.35, 0.85, 1.0] {
                let w = weight(-p8 + tick as f32 * p8, f);
                assert!(w >= last - 1e-6 && (0.0..=1.0).contains(&w));
                last = w;
            }
        }
        assert!(stretched(0.0, 0.0, 0.5).is_none());
        assert!(stretched(0.0, p8, f32::NAN).is_none());
    }
}
