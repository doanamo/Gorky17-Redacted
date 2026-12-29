//! shock_fade.rs: the electrified look (a stun gun's hit) fades out over its last `FADE_MS`
//! instead of stopping at once (a change to the original; Metal only). It ends when the
//! original's does.
//!
//! **The original:** a stun gun's hit queues on the target the draw state `DRAW_ELECTRIFIED`, its
//! hit animation, a wait of a set number of ticks, then the end of the state (`QueuedAction`).
//! While the state lasts, `character_draw` (`f_0042a2e0`) draws an effect pass over the model:
//! `current.3df`, additive, scrolled by the frame count (Runtime/Models.md, "Effect passes over a
//! model"). When the wait runs out, the state goes back to 0 and the current vanishes in one
//! frame.
//!
//! **The change:** while an electrified character's current step is that wait, with the end of
//! the state next, the time left is known: the wait's ticks less the part of a tick gone
//! (`TICK_FRACTION`). Over the last `FADE_MS` of it, `character_draw`'s hook has `dim_pass` scale
//! that pass's vertex colours (diffuse and specular, which the texture is multiplied by and
//! added to) down to black, which adds nothing: the current fades on a smooth curve while it
//! keeps moving, and is gone when the original cuts it. Not with the Software Renderer, which
//! draws the pass at a fixed 0.6 alpha. `--no-fading-shock` turns this off.

use bridge::characters::{ACTION_END_STATE, ACTION_WAIT, Character, DRAW_ELECTRIFIED, character_draw};
use bridge::program::TICK_FRACTION;
use bridge::Flow;
use std::sync::atomic::{AtomicU32, Ordering};

/// How long the current fades out at the end of its time (ms).
const FADE_MS: f32 = 400.0;
/// A game tick (30 a second), in ms.
const TICK_MS: f32 = 1000.0 / 30.0;

/// The effect pass's brightness while a fading character is drawn (f32 bits; 1 otherwise).
static BRIGHTNESS: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// `character_draw`'s hook.
pub fn draw(this: Character) -> Flow<()> {
    if !crate::state().direct3d || this.draw_state().get() != DRAW_ELECTRIFIED {
        return Flow::RunOriginal;
    }
    let brightness = brightness(this);
    if brightness >= 1.0 {
        return Flow::RunOriginal;
    }
    BRIGHTNESS.store(brightness.to_bits(), Ordering::Relaxed);
    character_draw::original(this);
    BRIGHTNESS.store(1.0f32.to_bits(), Ordering::Relaxed);
    Flow::Done(())
}

/// How bright an electrified character's current is, 0 to 1: below 1 as it fades out (and the light it
/// gives with it: render/shock_light.rs).
pub fn brightness(this: Character) -> f32 {
    if crate::state().original_shock_end {
        return 1.0;
    }
    // Eased: leaves gently and ends gently (smoothstep of the share of the fade left).
    let share = time_left(this).map_or(1.0, |left| (left / FADE_MS).clamp(0.0, 1.0));
    share * share * (3.0 - 2.0 * share)
}

/// The time until the game ends `this`'s electrified state (ms), when its current step is the
/// wait before the step that ends it.
fn time_left(this: Character) -> Option<f32> {
    let wait = this.action().get_checked()?;
    let next = this.queue_read().get();
    if wait.kind().get() != ACTION_WAIT || next == this.queue_write().get() || this.queued(next).kind().get() != ACTION_END_STATE {
        return None;
    }
    // Each tick takes one from the count, and the state ends on the tick that takes the last.
    let fraction = TICK_FRACTION.get();
    let fraction = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 };
    Some((wait.count().get() as f32 - fraction) * TICK_MS)
}

/// For ddraw.rs, at a draw that reads the second texture coordinates (an effect pass over a
/// model): while a fading character is drawn, its colours scaled to the fade's brightness.
pub fn dim_pass(vertices: &mut [crate::render::renderer::Vertex]) {
    let brightness = f32::from_bits(BRIGHTNESS.load(Ordering::Relaxed));
    if brightness >= 1.0 {
        return;
    }
    let dim = |colour: u32| {
        let [b, g, r, a] = colour.to_le_bytes();
        let scale = |c: u8| (c as f32 * brightness).round() as u8;
        u32::from_le_bytes([scale(b), scale(g), scale(r), a])
    };
    for v in vertices {
        v.diffuse = dim(v.diffuse);
        v.specular = dim(v.specular);
    }
}
