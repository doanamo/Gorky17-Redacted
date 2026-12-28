//! The bloom: a soft glow around what shines in the scene (lamps, screens, fires), so lights stand out of
//! the dark. Only what is far brighter than its surroundings glows, the less the brighter the
//! place is, and characters hardly outside the dark.
//! The passes: renderer/bloom.rs, bloom.metal. `--no-bloom`, `--bloom-strength` (Runtime/Light.md, "Bloom").

use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};

/// How bright the scene is around each place, for the bloom and the colour grade: looked at before the fires
/// are drawn (render/shadows/penumbra.rs, `upload`), as the eye is used to the place and not to the flames.
pub fn look_around() {
    let s = crate::state();
    let wanted = (s.bloom && s.bloom_strength > 0.0 || s.colour_grade || s.vignette || s.film_grain) && s.direct3d;
    if !wanted || CURRENT_SCREEN.get() != SCREEN_LOCATION || crate::render::original_look::drawing() || crate::render::enemy_pictures::recording() {
        return;
    }
    if let (Some((target, _)), Some(m)) = (s.ddraw.target_and_depth(), s.ddraw.metal.as_mut()) {
        m.surroundings_pass(target);
    }
}

/// The frame's bloom, after the scene and its depth of field (render/shadows/penumbra.rs, `upload`).
pub fn pass() {
    let s = crate::state();
    let wanted = s.bloom && s.bloom_strength > 0.0 && s.direct3d;
    if !wanted || CURRENT_SCREEN.get() != SCREEN_LOCATION || crate::render::original_look::drawing() || crate::render::enemy_pictures::recording() {
        return;
    }
    let strength = s.bloom_strength;
    if let (Some((target, _)), Some(m)) = (s.ddraw.target_and_depth(), s.ddraw.metal.as_mut()) {
        m.bloom_pass(target, strength);
    }
}
