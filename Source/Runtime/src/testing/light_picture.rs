//! The light picture of `--background` runs: nobody watches them and several may run side by side,
//! so they draw as little as their checks need. 640×480, without the effects over the whole
//! picture, 30 frames a second in real time, nothing drawn into the hidden window, and at macOS's
//! utility priority, which leaves the fast cores to the user's own programs. `--full-picture`
//! draws and runs as the player's game does (the tests, the measurements).
//!
//! The switches come after the command line's and before the settings file's (the first of two
//! counts), so what a run asks for by name is drawn: any switch of a feature (`--bloom`,
//! `--bloom-strength 2`) keeps the light picture's hands off it. Only drawing is left out,
//! nothing the game decides by, and nothing whose absence costs more than it saves: without the
//! real shadows, the whole-map scenery or the interface pass the game's own slower ways do the
//! work on the CPU (`Performance.md`, "Background runs").

use std::sync::atomic::{AtomicBool, Ordering};

/// The run has the light picture (set before the game's threads start).
pub static ON: AtomicBool = AtomicBool::new(false);

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// `--headless`: a light run whose locations and battles are drawn without their 3D models, which
/// are nearly all of a run's work (with the Software Renderer; the menus keep theirs, whose
/// drawing needs what its model's leaves behind). The rest of the picture stays because the game
/// needs it: each animated sprite in view reads the clock, which the deterministic clock counts as
/// time, so without them frames, and the random numbers seeded by the clock, would not be those of
/// the same run with a picture; and drawing a model says whether it is in view, without which
/// the mouse finds no chest (`object_draw`'s hook asks for none of its parts, so it still does).
pub static HEADLESS: AtomicBool = AtomicBool::new(false);

pub fn headless() -> bool {
    HEADLESS.load(Ordering::Relaxed)
}

/// Whether the model now drawn is left out (`headless`).
pub fn skips_models() -> bool {
    use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};
    headless() && CURRENT_SCREEN.get() == SCREEN_LOCATION
}

/// Puts the calling thread at the utility priority in a light run: called at the start of the
/// main, game and present threads.
pub fn lower_priority() {
    if on() {
        crate::render::text_edges::utility_priority();
    }
}

/// The screen's refreshes a second in a light run in real time (`--refresh-rate` for another).
pub const REFRESH_HZ: u64 = 30;

/// The seconds after which a light run ends by itself unless it gives `--quit-after`: one left
/// without an end would otherwise use a core until someone notices.
pub const LONGEST_RUN: u64 = 600;

/// What the light picture changes: the beginnings of the switches that keep it from doing so,
/// and its own switches.
const CHANGES: &[(&[&str], &[&str])] = &[
    (&["--metal-scale", "--render-scale"], &["--metal-scale", "1"]),
    (&["--smaa", "--no-smaa", "--msaa", "--battery-msaa"], &["--no-smaa", "--msaa", "1"]),
    // The game's own shadows' soft edge, worked out on the CPU (with --no-real-shadows; the real ones keep theirs).
    (&["--soft-shadows", "--shadow-penumbra"], &["--no-soft-shadows"]),
    (&["--shadow-light-scale"], &["--shadow-light-scale", "4"]),
    (&["--rim-light"], &["--no-rim-light"]),
    (&["--model-light"], &["--no-model-light"]),
    (&["--model-materials"], &["--no-model-materials"]),
    (&["--place-colour"], &["--no-place-colour"]),
    (&["--cloud-shadow"], &["--no-cloud-shadows"]),
    (&["--god-ray"], &["--no-god-rays"]),
    (&["--ground-mist"], &["--no-ground-mist"]),
    (&["--depth-of-field"], &["--no-depth-of-field"]),
    (&["--bloom"], &["--no-bloom"]),
    (&["--colour-grade"], &["--no-colour-grade"]),
    (&["--vignette"], &["--no-vignette"]),
    (&["--film-grain"], &["--no-film-grain"]),
    (&["--object-motion-blur"], &["--no-object-motion-blur"]),
    (&["--enhanced-videos", "--video-"], &["--no-enhanced-videos"]),
];

/// Off in a headless run too: it would work ahead there all the same. The runs that fill the upscaler's cache (`--neural-upscaler-cache`)
/// are headless and take the model from the settings file, so any of its switches counts as asking for it.
const UPSCALER: (&[&str], &[&str]) = (&["--neural-upscale"], &["--no-neural-upscaler"]);

/// The light picture's switches for a run with the command line `given`.
pub fn switches(given: &[String]) -> Vec<String> {
    // Menus, still drawn, cost least with the Software Renderer.
    const HEADLESS_CHANGES: &[(&[&str], &[&str])] = &[(&[], &["--no-metal", "--no-enhanced-videos"])];
    let changes = if headless() { HEADLESS_CHANGES } else { CHANGES };
    let asked = |names: &[&str]| given.iter().any(|a| names.iter().any(|n| a.starts_with(n)));
    changes.iter().chain([&UPSCALER]).filter(|(names, _)| !asked(names)).flat_map(|(_, own)| own.iter().map(|s| s.to_string())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_run_names_is_drawn() {
        let given = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
        let has = |line: &str, s: &str| switches(&given(line)).iter().any(|a| a == s);
        assert!(has("--background", "--no-bloom") && has("--background", "--metal-scale"));
        assert!(!has("--background --bloom", "--no-bloom"));
        assert!(!has("--background --god-ray-strength 2", "--no-god-rays"));
        assert!(!has("--background --render-scale 0.5", "--metal-scale"));
        assert!(!has("--background --no-smaa", "--msaa"), "--no-smaa alone asks for multisampling");
        assert!(has("--background --bloom", "--no-vignette"), "the rest stays light");
        assert!(has("--background --log-neural-upscaler", "--no-neural-upscaler"));
        assert!(!has("--background --neural-upscaler", "--no-neural-upscaler"));
        assert!(!has("--neural-upscaler-cache fill", "--no-neural-upscaler"), "the launcher's runs take the settings file's model");
    }

    #[test]
    fn the_switches_exist() {
        for s in switches(&[]).iter().filter(|s| s.starts_with("--no-")) {
            // The upscaler is off by default, but a settings file can turn it on.
            let default = if s == "--no-neural-upscaler" { "false" } else { "true" };
            assert_eq!(settings::default(&s["--no-".len()..]), Some(default), "{s}: no setting that is {default} by default");
        }
    }
}
