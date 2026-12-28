//! The colour grade and the vignette of the finished scene: the darker parts deeper, what is lit in the dark brighter and
//! what is lit in a bright place a little dimmer, dull colours a little richer; the picture's edges darker. The interface and the texts, drawn later, keep their colours.
//! The draw: renderer/colour_grade.rs, colour_grade.metal. `--no-colour-grade`, `--colour-grade-strength`,
//! `--no-vignette`, `--vignette-strength`
//! (Runtime/Light.md, "Colour grade").

use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};

/// Over the frame's finished scene (render/shadows/penumbra.rs, `upload`).
pub fn pass() {
    let s = crate::state();
    let (grade, vignette) = (if s.colour_grade { s.colour_grade_strength } else { 0.0 }, if s.vignette { s.vignette_strength } else { 0.0 });
    if (grade == 0.0 && vignette == 0.0) || !s.direct3d || CURRENT_SCREEN.get() != SCREEN_LOCATION || crate::render::original_look::drawing() || crate::render::enemy_pictures::recording() {
        return;
    }
    if let (Some((target, depth)), Some(m)) = (s.ddraw.target_and_depth(), s.ddraw.metal.as_mut()) {
        m.colour_grade_pass(target, depth, grade, vignette);
    }
}
