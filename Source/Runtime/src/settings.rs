//! The port's settings: `Settings.ini` at the project's root, a tracked file that lists every
//! setting the player may want (the features in FEATURES.md and their tuning) with a comment
//! for players and its default value. The game only reads it; players and the launcher edit it.
//! What the game remembers itself (window, options menu) is in `Saves/Registry.ini`
//! (platform/registry.rs).
//!
//! The file is plain INI; sections only group the settings. A setting is on or off (`true` or
//! `false`: each improvement of the port is on with `true`, the original game's behaviour comes
//! back with `false`) or has a value (`enemy-health = 1.3`). Each is also a command-line
//! switch: `--name` (true), `--no-name` (false), `--name VALUE`.
//!
//! The defaults are the tracked file as built (`DEFAULTS`): the code keeps no default of its
//! own. main.rs reads every setting through `on` and `value`: the command line first, then the
//! settings file's switches (`read`), then the default, so the command line wins.
//!
//! Which file (main.rs, `paths`): `--settings FILE`, else the root's, whatever the saves folder;
//! `--no-settings` reads none. A feature is on only where a file says so: an on-or-off setting
//! left out or empty is off, the original game's behaviour, so a battle replay recorded before
//! a feature existed (its `Settings.ini` lists every setting then in force) plays without it,
//! and a missing file is the original game. A value setting left out or empty takes its
//! default, the tracked file's value: most only tune a feature that is off without its
//! on-or-off setting. One whose own value is a feature (`ORIGINAL_VALUES`) takes the original
//! game's value instead, as an on-or-off setting is off.

use std::path::Path;

/// The tracked Settings.ini as built: every setting and its default.
const DEFAULTS: &str = include_str!("../../../Settings.ini");

/// Value settings whose own value is a feature: (name, the original game's value). A settings
/// file that leaves one out or empty, or no file, gives the original's value, as it leaves an
/// on-or-off setting off: no settings is the original game.
const ORIGINAL_VALUES: &[(&str, &str)] = &[
    // The original game deletes nothing: every replay kept.
    ("keep-replays", "0"),
    // The battle's pace in percent of the original's: 100 is the original.
    ("enemy-pauses", "100"),
    ("enemy-gap", "100"),
    ("turn-speed", "100"),
];

/// The settings in a settings file's text: (name, value), and the lines that are no setting.
fn parse(text: &str) -> (Vec<(&str, &str)>, Vec<String>) {
    let (mut settings, mut problems) = (Vec::new(), Vec::new());
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') || (line.starts_with('[') && line.ends_with(']')) {
            continue;
        }
        match line.split_once('=').map(|(n, v)| (n.trim(), v.trim())) {
            Some((name, value)) if !name.is_empty() && !name.starts_with('-') && !name.contains(char::is_whitespace) => settings.push((name, value)),
            _ => problems.push(format!("expected name = value: {line:?}")),
        }
    }
    (settings, problems)
}

/// The default of the setting `name` (without dashes), as the tracked file writes it.
pub fn default(name: &str) -> Option<&'static str> {
    parse(DEFAULTS).0.into_iter().find(|s| s.0 == name).map(|s| s.1)
}

/// The switches the settings file at `file` gives, and a warning for each line it cannot use;
/// without the file, every feature off.
pub fn read(file: &Path) -> (Vec<String>, Vec<String>) {
    match std::fs::read_to_string(file) {
        Ok(text) => switches(&text),
        Err(_) => original(),
    }
}

/// The switches of no settings file (`--no-settings`, or a missing file): every feature off.
pub fn original() -> (Vec<String>, Vec<String>) {
    switches("")
}

/// The switches a settings file's text gives: only the settings that differ from the defaults
/// (the others change nothing), each checked against its default's kind, `--no-name` for each
/// on-or-off setting the file leaves out or empty (a feature is on only where the file turns it
/// on, so an older file, a battle replay's, leaves a newer feature off) and `--name VALUE` for
/// each `ORIGINAL_VALUES` setting it leaves out or empty.
fn switches(text: &str) -> (Vec<String>, Vec<String>) {
    let (settings, mut problems) = parse(text);
    let given = |name: &str| settings.iter().any(|&(n, v)| n == name && !v.is_empty());
    let mut out: Vec<String> =
        parse(DEFAULTS).0.into_iter().filter(|&(name, d)| d == "true" && !given(name)).map(|(name, _)| format!("--no-{name}")).collect();
    for &(name, value) in ORIGINAL_VALUES.iter().filter(|&&(name, _)| !given(name)) {
        out.extend([format!("--{name}"), value.to_string()]);
    }
    for (name, value) in settings {
        let switch = matches!(value, "true" | "false");
        match default(name) {
            None => problems.push(format!("no setting named {name}")),
            _ if value.is_empty() => {}
            Some(d) if d == value => {}
            Some(d) if matches!(d, "true" | "false") != switch => {
                let kind = if switch { "a value such as" } else { "true or false, not" };
                problems.push(format!("{name} takes {kind} {}", if switch { d } else { value }));
            }
            Some(_) if value == "true" => out.push(format!("--{name}")),
            Some(_) if value == "false" => out.push(format!("--no-{name}")),
            Some(_) => out.extend([format!("--{name}"), value.to_string()]),
        }
    }
    (out, problems)
}

/// Whether the on-or-off setting `switch` (`--name`) is on in `args`: the first of `--name` and
/// `--no-name`, else the default.
pub fn on(args: &[String], switch: &str) -> bool {
    let name = switch.trim_start_matches("--");
    let off = format!("--no-{name}");
    match args.iter().find(|a| *a == switch || **a == off) {
        Some(a) => a == switch,
        None => default(name).unwrap_or_else(|| panic!("{switch}: no such setting in Settings.ini")) == "true",
    }
}

/// The value setting `switch` (`--name VALUE`) in `args`, read by `parse`: the first given, else
/// the default; a value `parse` refuses is reported and the default taken instead.
pub fn value<T>(args: &[String], switch: &str, parse: impl Fn(&str) -> Option<T>) -> T {
    let name = switch.trim_start_matches("--");
    let default = default(name).unwrap_or_else(|| panic!("{switch}: no such setting in Settings.ini"));
    if let Some(given) = args.iter().position(|a| a == switch).and_then(|i| args.get(i + 1)) {
        match parse(given) {
            Some(v) => return v,
            None => eprintln!("gorky17: warning: {switch} {given}: not a valid value; using {default}"),
        }
    }
    parse(default).unwrap_or_else(|| panic!("Settings.ini: {name} = {default} is not a valid value"))
}

/// Every setting with its value in force in `args` (the command line and the settings file's
/// switches, else the default), as a settings file.
pub fn effective(args: &[String]) -> String {
    let mut out = String::from("; The settings in force when this battle was recorded: every setting, as the game read it.\n");
    for (name, default) in parse(DEFAULTS).0 {
        let switch = format!("--{name}");
        let current = if matches!(default, "true" | "false") { on(args, &switch).to_string() } else { value(args, &switch, |v| Some(v.to_string())) };
        out.push_str(&format!("{name} = {current}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = include_str!("main.rs");
    const FEATURES: &str = include_str!("../../../Docs/FEATURES.md");

    fn defaults() -> Vec<(&'static str, &'static str)> {
        parse(DEFAULTS).0
    }

    fn is_switch(value: &str) -> bool {
        matches!(value, "true" | "false")
    }

    /// The names main.rs reads with `call("--name"`.
    fn read_by(call: &str) -> Vec<&'static str> {
        MAIN.split(&format!("{call}(\"--")).skip(1).map(|p| p.split('"').next().unwrap()).collect()
    }

    #[test]
    fn the_settings_file_is_whole() {
        let (all, problems) = parse(DEFAULTS);
        assert!(problems.is_empty(), "{problems:?}");
        for (name, value) in &all {
            assert!(!value.is_empty(), "{name}: the tracked file writes every default");
        }
        for (name, _) in ORIGINAL_VALUES {
            assert!(default(name).is_some_and(|d| !matches!(d, "true" | "false")), "ORIGINAL_VALUES: {name} is no value setting");
        }
        let mut names: Vec<_> = all.iter().map(|s| s.0).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all.len(), "a setting is listed twice");
        assert_eq!(switches(DEFAULTS), (Vec::new(), Vec::new()), "the defaults give no switches");
    }

    #[test]
    fn settings_become_switches() {
        let text = "; a comment\n[Widescreen]\nwide-menu = false\nblood-mist = true\nfps = true\n\n[Gameplay]\nenemy-health = 1.5\nenemy-gap = 0\nmsaa =\nrender-scale = off\nbroken line\n= 3\nno-such = 1\nwidescreen = 800\nmsaa = true\n";
        let (switches, problems) = switches(text);
        let own = ["--no-wide-menu", "--fps", "--enemy-health", "1.5", "--render-scale", "off"].map(String::from);
        assert!(switches.ends_with(&own), "{switches:?}");
        assert_eq!(problems.len(), 5, "{problems:?}");
    }

    #[test]
    fn a_missing_file_is_the_original_game() {
        let (off, problems) = read(Path::new("/no/such/folder/Settings.ini"));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(off, switches("").0);
        assert_eq!(off.len(), defaults().iter().filter(|&&(_, d)| d == "true").count() + 2 * ORIGINAL_VALUES.len(), "every feature off");
        assert_eq!(value(&off, "--keep-replays", |v| v.parse::<usize>().ok()), 0, "no file: every replay kept");
        let mut args: Vec<String> = vec!["--stun-resistance".into()];
        args.extend(off);
        assert!(on(&args, "--stun-resistance") && !on(&args, "--aggressive-enemies"), "the command line wins over the file");
    }

    #[test]
    fn features_left_out_are_off() {
        let (switches, problems) = switches("blood-mist = true\nstun-resistance =\n");
        assert!(problems.is_empty(), "{problems:?}");
        let mut expected: Vec<String> =
            defaults().into_iter().filter(|&(n, d)| d == "true" && n != "blood-mist").map(|(n, _)| format!("--no-{n}")).collect();
        expected.extend(ORIGINAL_VALUES.iter().flat_map(|&(name, value)| [format!("--{name}"), value.to_string()]));
        assert_eq!(switches, expected, "every improvement but the one turned on, the empty one too; no opt-in; a left-out value only from ORIGINAL_VALUES");
        assert!(!super::switches("keep-replays = 5\n").0.iter().any(|s| s == "0"), "a file that gives the value keeps it");
        assert!(switches.contains(&"--no-stun-resistance".to_string()));
    }

    #[test]
    fn settings_are_read_with_their_defaults() {
        let args: Vec<String> = ["--no-wide-menu", "--wide-menu", "--enemy-health", "2", "--msaa", "3", "--fps"].map(String::from).to_vec();
        assert!(!on(&args, "--wide-menu"), "the first place wins");
        assert!(on(&args, "--blood-mist") && on(&args, "--fps") && !on(&args, "--low-power"));
        assert_eq!(value(&args, "--enemy-health", |v| v.parse::<f32>().ok()), 2.0);
        assert_eq!(value(&args, "--boss-health", |v| v.parse::<f32>().ok()), 1.0);
        let msaa = |v: &str| v.parse::<u32>().ok().filter(|v| [1, 2, 4, 8].contains(v));
        assert_eq!(value(&args, "--msaa", msaa), 4, "a value that isn't valid gives the default");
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
            assert!(default(name).is_some(), "main.rs reads --{name}, which has no setting in Settings.ini");
        }
        assert!(!MAIN.contains("\"--original-"), "an improvement's switch is named after it: true is ours, --no-… the original");
    }

    #[test]
    fn every_feature_has_a_switch() {
        // Only the port's groundwork ("## Mac port") has no way back.
        for section in FEATURES.split("\n## ").skip(1).filter(|s| !s.starts_with("Mac port\n")) {
            for entry in section.lines().filter(|l| l.starts_with("- **")) {
                assert!(entry.contains("Off: `--") || entry.contains("On: `--"), "FEATURES.md: a feature without a setting: {entry}");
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
        // FEATURES.md names an improvement's way back: --no-name.
        let setting = |f: &str| f.strip_prefix("no-").filter(|n| names.contains(n)).unwrap_or(f).to_string();
        // A switch that is no setting is for development (main.rs reads it with flag or value).
        for f in &features {
            let known = names.contains(&setting(f).as_str()) || MAIN.contains(&format!("\"--{f}\""));
            assert!(known, "FEATURES.md names --{f}, which is neither a setting in Settings.ini nor a switch main.rs reads");
        }
        for &name in &names {
            let named = features.iter().any(|f| setting(f) == name) || prefixes.iter().any(|p| name.starts_with(p.as_str()));
            assert!(named, "{name} is in Settings.ini but FEATURES.md names no --{name} or --no-{name}");
        }
    }
}
