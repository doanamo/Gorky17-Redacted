//! What each setting accepts (`kind`): one definition for the runtime, which refuses any other
//! value (`value`), and for the launcher, which picks its input from it (a checkbox, a list, a
//! number field or a text field) and marks what it would refuse.

/// What a setting accepts.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// On or off: `true` or `false`.
    Switch,
    /// One of these words or numbers.
    Choice(&'static [&'static str]),
    /// A whole number in this range, both ends included.
    Integer { min: i64, max: i64 },
    /// A number in this range, both ends included.
    Number { min: f64, max: f64 },
    /// A folder, from the settings file's folder or a full path.
    Folder,
    /// Free text the setting's own check accepts; the presets are offered to pick from.
    Text { presets: &'static [&'static str], accepts: fn(&str) -> bool },
}

impl Kind {
    /// Whether the setting takes `value`.
    pub fn accepts(&self, value: &str) -> bool {
        match *self {
            Kind::Switch => crate::is_switch(value),
            Kind::Choice(choices) => choices.contains(&value),
            Kind::Integer { min, max } => value.parse::<i64>().is_ok_and(|v| (min..=max).contains(&v)),
            Kind::Number { min, max } => value.parse::<f64>().is_ok_and(|v| (min..=max).contains(&v)),
            Kind::Folder => !value.is_empty(),
            Kind::Text { accepts, .. } => accepts(value),
        }
    }
}

/// On-or-off settings and choices that only mean something on the Mac (Metal, the Mac's own
/// cursor): the launcher hides them elsewhere.
pub const MAC_ONLY: &[&str] = &["metal", "mac-cursor"];

/// What the setting `name` accepts: a value setting's kind from `VALUES`, else on or off.
pub fn kind(name: &str) -> Kind {
    VALUES.iter().find(|v| v.0 == name).map_or(Kind::Switch, |v| v.1)
}

/// Every value setting's kind. The runtime's own parser of each setting (main.rs) reads the value
/// into its type; it never accepts more than this.
const VALUES: &[(&str, Kind)] = &[
    ("game-folder", Kind::Folder),
    ("msaa", Kind::Choice(&["1", "2", "4", "8"])),
    ("battery-msaa", Kind::Choice(&["1", "2", "4", "8"])),
    ("filter", Kind::Choice(&["metalfx", "smooth", "sharp"])),
    ("render-scale", Kind::Text { presets: &["auto", "off", "0.5", "720p", "1080p", "1440p", "2160p"], accepts: render_scale }),
    ("upscale-filter", Kind::Choice(&["bicubic", "bilinear"])),
    ("upscale-sharpness", Kind::Number { min: 0.0, max: 1.0 }),
    ("texture-scale", Kind::Choice(&["1", "2", "4"])),
    ("shadow-strength", Kind::Number { min: 0.0, max: 2.0 }),
    ("shadow-body", Kind::Number { min: 0.0, max: 1.0 }),
    ("shadow-texture", Kind::Choice(&["256", "512", "1024"])),
    ("shadow-penumbra", Kind::Number { min: 0.0, max: 1.0 }),
    ("widescreen-width", Kind::Text { presets: &["auto", "854", "960"], accepts: widescreen_width }),
    ("video-filter", Kind::Choice(&["metalfx", "metalfx-direct", "bilinear"])),
    ("video-deblock", Kind::Integer { min: 0, max: 32 }),
    ("video-nlmeans", Kind::Number { min: 0.0, max: 10.0 }),
    ("video-grain", Kind::Integer { min: 0, max: 32 }),
    ("soundtrack-folder", Kind::Folder),
    ("soldier-max-distance", Kind::Integer { min: 1, max: 10 }),
    ("enemy-health", Kind::Number { min: 0.1, max: 10.0 }),
    ("boss-health", Kind::Number { min: 0.1, max: 10.0 }),
    ("enemy-damage", Kind::Text { presets: &["built-in"], accepts: not_empty }),
    ("enemy-pauses", Kind::Integer { min: 1, max: 100 }),
    ("enemy-gap", Kind::Integer { min: 0, max: 100 }),
    ("turn-speed", Kind::Integer { min: 100, max: 400 }),
    ("keep-replays", Kind::Integer { min: 0, max: 100_000 }),
];

/// `render-scale`: auto, off (or 1), a share between 0 and 1, or a height of at least 480 lines
/// (`1080` or `1080p`).
fn render_scale(value: &str) -> bool {
    let v = value.trim().to_ascii_lowercase();
    if matches!(v.as_str(), "auto" | "off" | "1" | "1.0") {
        return true;
    }
    if let Ok(height) = v.strip_suffix('p').unwrap_or(&v).parse::<u32>() {
        return height >= 480;
    }
    v.parse::<f32>().is_ok_and(|r| r > 0.0 && r < 1.0)
}

/// `widescreen-width`: auto, or a width of 640 to 960 game pixels.
fn widescreen_width(value: &str) -> bool {
    value == "auto" || value.parse::<u32>().is_ok_and(|w| (640..=960).contains(&w))
}

/// Any text but none (`enemy-damage`: built-in, or a file).
fn not_empty(value: &str) -> bool {
    !value.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{defaults, is_switch};

    #[test]
    fn every_setting_has_its_kind() {
        for (name, default) in defaults() {
            let kind = kind(name);
            assert_eq!(matches!(kind, Kind::Switch), is_switch(default), "{name}: on or off exactly when its default is true or false");
            assert!(kind.accepts(default), "{name}: its kind refuses its default {default}");
            if let Kind::Text { presets, accepts } = kind {
                assert!(presets.iter().all(|p| accepts(p)), "{name}: a preset its check refuses");
            }
        }
        for (name, _) in VALUES {
            assert!(defaults().iter().any(|d| d.0 == *name), "{name}: no such setting in Settings.ini");
        }
        for name in MAC_ONLY {
            assert!(crate::default(name).is_some(), "MAC_ONLY: {name} is no setting");
        }
    }

    #[test]
    fn kinds_check_values() {
        assert!(kind("render-scale").accepts("1080p") && kind("render-scale").accepts("0.5") && !kind("render-scale").accepts("2"));
        assert!(kind("widescreen-width").accepts("854") && !kind("widescreen-width").accepts("1200"));
        assert!(kind("turn-speed").accepts("400") && !kind("turn-speed").accepts("99") && !kind("turn-speed").accepts("1.5"));
        assert!(kind("enemy-health").accepts("0.1") && !kind("enemy-health").accepts("x"));
        assert!(kind("fps").accepts("false") && !kind("fps").accepts("1"));
    }
}
