//! The colour grade and the vignette of the finished scene: the darker parts deeper, what is lit in the dark brighter and
//! what is lit in a bright place a little dimmer, dull colours a little richer; the picture's edges darker; a moving
//! film grain in the dark. The interface and the texts, drawn later, keep their colours.
//! The draw: renderer/colour_grade.rs, colour_grade.metal. `--no-colour-grade`, `--colour-grade-strength`,
//! `--no-vignette`, `--vignette-strength`, `--no-film-grain`, `--film-grain-strength`
//! (Runtime/Light.md, "Colour grade").

use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};

/// The film grain's pictures a second, as a film's.
const PICTURES: f64 = 24.0;

/// Over the frame's finished scene (render/shadows/penumbra.rs, `upload`).
pub fn pass() {
    let s = crate::state();
    let (grade, vignette) = (if s.colour_grade { s.colour_grade_strength } else { 0.0 }, if s.vignette { s.vignette_strength } else { 0.0 });
    let grain = if s.film_grain { s.film_grain_strength } else { 0.0 };
    if (grade == 0.0 && vignette == 0.0 && grain == 0.0) || !s.direct3d || CURRENT_SCREEN.get() != SCREEN_LOCATION || crate::render::original_look::drawing() || crate::render::enemy_pictures::recording() {
        return;
    }
    let picture = (s.frame_time().as_secs_f64() * PICTURES) as u64 % 4096;
    if let (Some((target, depth)), Some(m)) = (s.ddraw.target_and_depth(), s.ddraw.metal.as_mut()) {
        m.colour_grade_pass(target, depth, grade, vignette, [grain, picture as f32]);
    }
}
