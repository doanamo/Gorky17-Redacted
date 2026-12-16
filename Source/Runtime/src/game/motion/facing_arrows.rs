//! facing_arrows.rs: the arrows around a hero being turned pulse at the same speed at any frame rate.
//!
//! **The original:** `facing_arrows_draw` (f_00453380) draws `facingArrow.3df` on the free
//! fields next to the hero (`facing_arrow_draw`, f_00453040, one per side). Each arrow's size
//! swings with the sine of a phase, and every call adds a step (1.0, a constant) to it:
//! one step per **drawn frame**. So the pulse runs as fast as the game draws: about 4.8 times
//! a second at 30 frames a second, twice that at the 60 the port (and a fast Windows PC) draws.
//!
//! **How:** before each drawing of the location the phase is set from the game's own time:
//! one step per **tick** (30 a second), blended between ticks by the game's fraction, so it
//! moves smoothly on every frame and as fast at 60 frames as the original did at 30. The
//! game's own step still runs, so we set it one step back. The phase is kept within one
//! turn of the circle (the size only depends on its sine). F1's original look (original_look.rs)
//! sets it by whole ticks, as the original drew them at 30 frames a second.
//! `--no-steady-arrow-pulse` turns this off (the original).
//!
//! **A new texture:** the game's arrow texture is lopsided (a drop shadow on one side only) and
//! shows its 32×32 texels at the window's size. A `replace` hook runs `facing_arrows_draw` as it
//! is, marking its draws (`drawing`), and render/renderer.rs draws them with our smooth, symmetrical
//! arrow in the same style instead (render/textures/arrow.rs). `--no-smooth-arrows`: the game's texture.

use std::cell::Cell;

use crate::state;
use bridge::Flow;
use bridge::battle::{FACING_ARROW_PHASE, FACING_ARROW_STEP, facing_arrows_draw};

/// The phase for a game time of `tick + fraction` ticks, one `step` per tick, within one turn.
fn phase(tick: u32, fraction: f32, step: f32) -> f32 {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
    ((tick as f64 + f as f64) * step as f64).rem_euclid(std::f64::consts::TAU) as f32
}

/// Before the location's drawing (camera.rs).
pub fn before_draw(tick: u32, fraction: f32) {
    let step = FACING_ARROW_STEP.get();
    FACING_ARROW_PHASE.set(phase(tick, fraction, step) - step);
}

thread_local! {
    /// Inside `facing_arrows_draw`, run by `draw`.
    static DRAWING: Cell<bool> = const { Cell::new(false) };
}

/// The draws now are the facing arrows', to be drawn with our texture (render/textures/arrow.rs).
pub fn drawing() -> bool {
    DRAWING.with(Cell::get)
}

/// Hook on `facing_arrows_draw`: runs it with its draws marked.
pub fn draw(field_x: i32, field_y: i32) -> Flow {
    if state().original_arrows {
        return Flow::RunOriginal;
    }
    DRAWING.with(|d| d.set(true));
    facing_arrows_draw::original(field_x, field_y);
    DRAWING.with(|d| d.set(false));
    Flow::Done(())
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
