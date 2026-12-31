//! The port's settings: defined and read through the shared crate (Source/Settings), which holds
//! every setting with its default, kind and description, the player's file (`Saves/Settings.ini`)
//! and how the command line, the file and the defaults combine. This module checks that the
//! runtime and the documents agree with the file: main.rs reads every setting with its kind,
//! and Features.md names the same switches.

pub use ::settings::{effective, on, original, player, read, value, with_new_names};

#[cfg(test)]
mod tests {
    use ::settings::{LAUNCHER_ONLY, default, is_switch};

    const MAIN: &str = include_str!("main.rs");
    const FEATURES: &str = include_str!("../../../Docs/Features.md");

    /// The game's settings (all but the launcher's own) and their defaults.
    fn defaults() -> Vec<(&'static str, &'static str)> {
        ::settings::defaults().into_iter().filter(|(name, _)| !LAUNCHER_ONLY.contains(name)).collect()
    }

    /// The names main.rs reads with `call("--name"`.
    fn read_by(call: &str) -> Vec<&'static str> {
        MAIN.split(&format!("{call}(\"--")).skip(1).map(|p| p.split('"').next().unwrap()).collect()
    }

    #[test]
    fn main_reads_every_setting_with_its_default() {
        let values = MAIN.split("let option_values").nth(1).unwrap().split(';').next().unwrap();
        let (ons, read) = (read_by("on"), read_by("setting"));
        for (name, value) in defaults() {
            let in_values = values.contains(&format!("\"--{name}\""));
            if is_switch(value) {
                assert!(ons.contains(&name), "{name}: main.rs reads no on(\"--{name}\")");
                assert!(!in_values, "--{name} is on or off: not in option_values");
            } else {
                assert!(read.contains(&name), "{name}: main.rs reads no setting(\"--{name}\", …)");
                assert!(in_values, "--{name} takes a value: add it to option_values");
            }
            for call in ["flag", "value", "number_after"] {
                assert!(!MAIN.contains(&format!("{call}(\"--{name}\"")), "{call}(\"--{name}\") skips the setting's default: use on or setting");
            }
        }
        for name in ons.iter().chain(&read) {
            assert!(default(name).is_some(), "main.rs reads --{name}, which is no setting (Source/Settings)");
        }
        // `original-look` is no way back: it picks which of the original's looks F1 shows.
        assert!(!MAIN.replace("\"--original-look\"", "").contains("\"--original-"), "an improvement's switch is named after it: true is ours, --no-… the original");
    }

    #[test]
    fn every_feature_has_a_switch() {
        // Only the port's groundwork ("## Mac port") has no way back.
        for section in FEATURES.split("\n## ").skip(1).filter(|s| !s.starts_with("Mac port\n")) {
            for entry in section.lines().filter(|l| l.starts_with("- **")) {
                assert!(entry.contains("Off: `--") || entry.contains("On: `--"), "Features.md: a feature without a setting: {entry}");
            }
        }
    }

    #[test]
    fn settings_and_features_name_the_same_switches() {
        let names: Vec<_> = defaults().iter().map(|s| s.0).collect();
        let (mut features, mut prefixes) = (Vec::new(), Vec::new());
        for part in FEATURES.split("`--").skip(1) {
            let name: String = part.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
            match part[name.len()..].chars().next() {
                Some('*') => prefixes.push(name),
                Some('…') => {} // "--no-…": the kind, not a switch
                _ => features.push(name),
            }
        }
        // Features.md names an improvement's way back: --no-name.
        let setting = |f: &str| f.strip_prefix("no-").filter(|n| names.contains(n)).unwrap_or(f).to_string();
        // A switch that is no setting is for development (main.rs reads it with flag or value).
        for f in &features {
            let known = names.contains(&setting(f).as_str()) || MAIN.contains(&format!("\"--{f}\""));
            assert!(known, "Features.md names --{f}, which is neither a setting (Source/Settings) nor a switch main.rs reads");
        }
        for &name in &names {
            let named = features.iter().any(|f| setting(f) == name) || prefixes.iter().any(|p| name.starts_with(p.as_str()));
            assert!(named, "{name} is a setting but Features.md names no --{name} or --no-{name}");
        }
    }
}
