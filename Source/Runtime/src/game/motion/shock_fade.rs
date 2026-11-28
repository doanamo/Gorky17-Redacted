//! shock_fade.rs: the electrified look (a stun gun's hit) fades out over `FADE_MS` instead of
//! stopping at once (a change to the original; Metal only).
//!
//! **The original:** while a character's draw state is `DRAW_ELECTRIFIED`, `character_draw`
//! (`f_0042a2e0`) draws an effect pass over its model: `current.3df`, additive, scrolled by the
//! frame count (RUNTIME.md, "Effect passes over a model"). When its queued action ends, the state
//! goes back to 0 and the next frame draws the plain model: the current vanishes in one frame.
//!
//! **The change:** `character_draw`'s hook notes when each character was last drawn electrified.
//! For `FADE_MS` after that, a character back in state 0 is drawn by the game's own electrified
//! draw again (its state set to electrified for that call only, then 0 again), and `dim_pass`
//! scales that pass's vertex colours (diffuse and specular, which the texture is multiplied by
//! and added to) down to black, which adds nothing: the current fades on a smooth curve while it
//! keeps moving. Not with the Software Renderer, which draws the pass at a fixed 0.6 alpha (it
//! would stay whole, then vanish). `--original-shock-end` turns this off.

use bridge::characters::{Character, DRAW_ELECTRIFIED, character_draw};
use bridge::Flow;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

/// How long the current fades out (ms of game time).
const FADE_MS: u32 = 600;

/// The characters seen electrified lately: when (clock ms, for `FADE_MS`) and whether their
/// fade has started (logged once).
static LAST_SEEN: Mutex<Vec<(Character, u32, bool)>> = Mutex::new(Vec::new());
/// The effect pass's brightness while a fading character is drawn (f32 bits; 1 otherwise).
static BRIGHTNESS: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// `character_draw`'s hook.
pub fn draw(this: Character) -> Flow<()> {
    let st = crate::state();
    if st.original_shock_end || !st.direct3d {
        return Flow::RunOriginal;
    }
    let now = st.clock.now().as_millis() as u32;
    let state = this.draw_state();
    let since = {
        let mut seen = LAST_SEEN.lock().unwrap();
        seen.retain(|&(_, at, _)| now.wrapping_sub(at) < FADE_MS);
        if state.get() == DRAW_ELECTRIFIED {
            seen.retain(|&(c, _, _)| c != this);
            seen.push((this, now, false));
            return Flow::RunOriginal;
        }
        match seen.iter_mut().find(|(c, _, _)| *c == this) {
            Some((_, at, started)) if state.get() == 0 => {
                if !*started {
                    *started = true;
                    eprintln!("gorky17: shock fade: {this:?} fades out");
                }
                now.wrapping_sub(*at)
            }
            _ => return Flow::RunOriginal,
        }
    };
    // Eased: leaves gently and ends gently (smoothstep of the time left).
    let left = 1.0 - since as f32 / FADE_MS as f32;
    BRIGHTNESS.store((left * left * (3.0 - 2.0 * left)).to_bits(), Ordering::Relaxed);
    state.set(DRAW_ELECTRIFIED);
    character_draw::original(this);
    state.set(0);
    BRIGHTNESS.store(1.0f32.to_bits(), Ordering::Relaxed);
    Flow::Done(())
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
