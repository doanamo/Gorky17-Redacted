//! What a setting accepts (its `Kind`, given in table.rs): one definition for the runtime, which
//! refuses any other value (`value`), and for the launcher, which picks its input from it (a checkbox, a list, a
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
    /// A folder, from the project's folder or a full path; empty while none is chosen.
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
            Kind::Folder => true,
            Kind::Text { accepts, .. } => accepts(value),
        }
    }
}

/// On-or-off settings and choices that only mean something on the Mac (Metal, the Mac's own
/// cursor): the launcher hides them elsewhere.
pub const MAC_ONLY: &[&str] = &["metal", "mac-cursor"];

/// Settings of the launcher itself: the game is never given them, a replay doesn't record them
/// and the launcher's "Original game" leaves them.
pub const LAUNCHER_ONLY: &[&str] = &["keep-launcher-open", "launcher-sounds"];

/// What the setting `name` accepts (on or off for a name that is no setting).
pub fn kind(name: &str) -> Kind {
    crate::setting(name).map_or(Kind::Switch, |s| s.kind)
}

/// `render-scale`: auto, off (or 1), a share between 0 and 1, or a height of at least 480 lines
/// (`1080` or `1080p`).
pub(crate) fn render_scale(value: &str) -> bool {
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
pub(crate) fn widescreen_width(value: &str) -> bool {
    value == "auto" || value.parse::<u32>().is_ok_and(|w| (640..=960).contains(&w))
}

/// Any text but none (`enemy-damage`: built-in, or a file).
pub(crate) fn not_empty(value: &str) -> bool {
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
        for name in MAC_ONLY.iter().chain(LAUNCHER_ONLY) {
            assert!(crate::default(name).is_some(), "MAC_ONLY or LAUNCHER_ONLY: {name} is no setting");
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
