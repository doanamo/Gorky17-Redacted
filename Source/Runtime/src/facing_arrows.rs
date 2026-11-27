//! facing_arrows.rs: the arrows around a hero being turned pulse at the same speed at any frame rate.
//!
//! **The original:** `facing_arrows_draw` (f_00453380) draws `facingArrow.3df` on the free
//! fields next to the hero (`facing_arrow_draw`, f_00453040, one per side). Each arrow's size
//! swings with `sin(PHASE)`, and every call adds STEP (1.0, a constant at 0x5247a0) to PHASE:
//! one step per **drawn frame**. So the pulse runs as fast as the game draws: about 4.8 times
//! a second at 30 frames a second, twice that at the 60 the port (and a fast Windows PC) draws.
//!
//! **How:** before each drawing of the location the phase is set from the game's own time:
//! one STEP per **tick** (30 a second), blended between ticks by the game's fraction, so it
//! moves smoothly on every frame and as fast at 60 frames as the original did at 30. The
//! game's own `+= STEP` still runs, so we set it one STEP back. The phase is kept within one
//! turn of the circle (the size only depends on its sine).
//! `--frame-arrows` turns this off (the original).
//!
//! **A new texture:** the game's arrow texture is lopsided (a drop shadow on one side only) and
//! shows its 32×32 texels at the window's size. A `replace` hook runs `facing_arrows_draw` as it
//! is, marking its draws (`drawing`), and direct3d.rs draws them with our smooth, symmetrical
//! arrow in the same style instead (arrow_texture.rs). `--original-arrows`: the game's texture.

use std::cell::Cell;

use bridge::raw::{arg, rd32, wr32, Cpu};
use crate::state;
use bridge::raw::call_guest;

/// `facing_arrows_draw` (cdecl, two arguments; hooks.txt).
pub const FACING_ARROWS_DRAW: u32 = 0x0045_3380;

const PHASE: u32 = 0x0065_1c9c; // float, radians: the arrows' pulse
const STEP: u32 = 0x0052_47a0; // float: what each drawing adds to PHASE (1.0)

/// The phase for a game time of `tick + fraction` ticks, one `step` per tick, within one turn.
fn phase(tick: u32, fraction: f32, step: f32) -> f32 {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
    ((tick as f64 + f as f64) * step as f64).rem_euclid(std::f64::consts::TAU) as f32
}

/// Before the location's drawing (camera.rs).
pub fn before_draw(tick: u32, fraction: f32) {
    let step = f32::from_bits(rd32(STEP));
    wr32(PHASE, (phase(tick, fraction, step) - step).to_bits());
}

thread_local! {
    /// Inside `facing_arrows_draw`, run by `draw`.
    static DRAWING: Cell<bool> = const { Cell::new(false) };
}

/// The draws now are the facing arrows', to be drawn with our texture (arrow_texture.rs).
pub fn drawing() -> bool {
    DRAWING.with(Cell::get)
}

/// `facing_arrows_draw` has been called: runs it with its draws marked. Returns true if our
/// code did the work.
pub fn draw(c: &mut Cpu) -> bool {
    if state().original_arrows || drawing() {
        return false;
    }
    let args = [arg(c, 0), arg(c, 1)];
    DRAWING.with(|d| d.set(true));
    call_guest(c, FACING_ARROWS_DRAW, &args);
    DRAWING.with(|d| d.set(false));
    c.esp += 4; // a plain `ret` (cdecl)
    true
}

#[cfg(test)]
mod tests {
    use super::phase;

    #[test]
    fn one_step_per_tick() {
        assert_eq!(phase(0, 0.0, 1.0), 0.0);
        assert_eq!(phase(0, 0.5, 1.0), 0.5);
        assert_eq!(phase(3, 0.0, 1.0), 3.0);
        assert!((phase(7, 0.0, 1.0) - (7.0 - std::f32::consts::TAU)).abs() < 1e-6);
        assert_eq!(phase(2, 7.0, 1.0), 3.0);
        assert_eq!(phase(2, f32::NAN, 1.0), 3.0);
        // Far into a game, still exact enough (f64) and within one turn.
        let p = phase(3_000_000, 0.25, 1.0);
        assert!((0.0..std::f32::consts::TAU).contains(&p));
    }
}
