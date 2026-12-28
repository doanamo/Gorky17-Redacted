//! The colour grade of the finished scene: the darker parts deeper, what is lit in the dark brighter and
//! what is lit in a bright place a little dimmer, dull colours a little richer. The interface and the texts, drawn later, keep their colours.
//! The draw: renderer/colour_grade.rs, colour_grade.metal. `--no-colour-grade`, `--colour-grade-strength`
//! (Runtime/Light.md, "Colour grade").

use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};

/// Over the frame's finished scene (render/shadows/penumbra.rs, `upload`).
pub fn pass() {
    let s = crate::state();
    let wanted = s.colour_grade && s.colour_grade_strength > 0.0 && s.direct3d;
    if !wanted || CURRENT_SCREEN.get() != SCREEN_LOCATION || crate::render::original_look::drawing() || crate::render::enemy_pictures::recording() {
        return;
    }
    let strength = s.colour_grade_strength;
    if let (Some((target, depth)), Some(m)) = (s.ddraw.target_and_depth(), s.ddraw.metal.as_mut()) {
        m.colour_grade_pass(target, depth, strength);
    }
}
