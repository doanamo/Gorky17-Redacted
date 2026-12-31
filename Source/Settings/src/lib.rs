//! The port's settings, defined in code (`table.rs`): every setting's section, default, kind and
//! description for players, the one place for the runtime, the launcher and the player's
//! settings file alike.
//!
//! **The player's file** is `Settings.ini` in the saves folder (`Saves/Settings.ini`). Nothing
//! tracks it: the game (in a run that isn't in the background) and the launcher write it from
//! the table (`file_text`), every setting with its description and default, keeping the player's
//! values (`Document`). Only a setting the player changed has a value, and keeps it until it is
//! reverted, even when it equals the default: a build whose default it is (an older one, such as
//! a worktree's sharing `Saves/`) must not take it away from one with another default. One left
//! out or empty takes its default, so a file written by an older version gets each newer setting,
//! and each changed default, as this version has it; a setting this version doesn't know is
//! kept at the end (a newer version's, such as a worktree's sharing `Saves/`) and warned of.
//! Without the file, the game starts with the defaults and writes it.
//!
//! **Any other file** (`--settings FILE`: a battle replay's `Settings.ini`, which lists every
//! setting in force when it was recorded) is only read, and there a feature is on only where the
//! file says so: an on-or-off setting left out or empty is off, the original game's behaviour,
//! so a replay recorded before a feature existed plays without it. A value setting left out or
//! empty takes its default, except one whose own value is a feature (`ORIGINAL_VALUES`), which
//! takes the original game's value. `--no-settings` reads no file: the original game.
//!
//! A setting is on or off (`true` or `false`: each improvement of the port is on with `true`,
//! the original game's behaviour comes back with `false`) or has a value (`enemy-health = 1`).
//! Each is also a command-line switch: `--name` (true), `--no-name` (false), `--name VALUE`. The
//! runtime's main.rs reads every setting through `on` and `value`: the command line first, then
//! the file's switches, then the default, so the command line wins.

/// The port's version (such as "0.1"), shown in the game's and the launcher's title bars. Its one
/// source is `Source/Version.txt`.
pub const VERSION: &str = include_str!("../../Version.txt").trim_ascii();

/// The program's name on the Mac, for the game and the launcher alike (not a setting, but
/// shared by the same two).
#[cfg(target_os = "macos")]
pub mod app_name;
mod document;
mod kinds;
pub mod archive;
pub mod release;
mod table;
pub mod upscaler;

pub use document::Document;
pub use kinds::{Kind, LAUNCHER_ONLY, MAC_ONLY, kind};
pub use table::{SECTIONS, SETTINGS, Section, Setting};

use std::path::Path;

/// Value settings whose own value is a feature: (name, the original game's value). A file read
/// as a replay's that leaves one out or empty, or no file, gives the original's value, as it
/// leaves an on-or-off setting off: no settings is the original game.
pub const ORIGINAL_VALUES: &[(&str, &str)] = &[
    // The original game deletes nothing: every replay kept.
    ("keep-replays", "0"),
    // The battle's pace in percent of the original's: 100 is the original.
    ("enemy-pauses", "100"),
    ("enemy-gap", "100"),
    ("turn-speed", "100"),
    ("walk-speed", "100"),
    // The turns the original's Stun Gun takes to recharge.
    ("stun-gun-recharge", "4"),
    // The turns the original's Medusa takes until she can stun again.
    ("medusa-stun-recharge", "4"),
    // The original offers no other screen size.
    ("hardware-look-resolution", "640x480"),
];

/// Settings that were renamed: (old name, new name). A file that gives an old name (an older
/// player's file, a replay recorded before the rename) is read as if it gave the new one, unless
/// it also gives the new one; the player's file is then written with the new name.
pub const RENAMED: &[(&str, &str)] = &[
    ("background-slowdown", "background-limit"),
    ("soundtrack", "high-quality-soundtrack"),
    ("garcia-flammable-ai", "flammable-combo"),
    ("push-button-heals", "auto-heal-button"),
    ("shots-from-the-gun", "fix-weapon-effects"),
    ("wide-sound", "fix-positional-audio"),
    ("better-decoy", "weaker-decoy"),
    ("start-in-original-look", "start-look"),
    ("blood-mist", "fluid-blood"),
    ("ai-upscaler", "neural-upscaler"),
    ("ai-upscaler-model", "neural-upscaler-model"),
    ("ai-upscaler-precision", "neural-upscaler-precision"),
    ("ai-upscaler-while-playing", "neural-upscaler-while-playing"),
    ("ai-upscaler-frame-rate", "neural-upscaler-frame-rate"),
    ("ai-upscaler-loading-wait", "neural-upscaler-loading-wait"),
    ("ai-upscaled-backgrounds", "neural-upscaled-backgrounds"),
    ("ai-upscaled-animated-scenery", "neural-upscaled-animated-scenery"),
    ("ai-upscaled-textures", "neural-upscaled-textures"),
    ("ai-upscaled-portraits", "neural-upscaled-portraits"),
    ("ai-upscaled-item-icons", "neural-upscaled-item-icons"),
    ("ai-upscaled-interface", "neural-upscaled-interface"),
];

/// Development switches that were renamed, which no settings file gives: (old name, new name).
const RENAMED_SWITCHES: &[(&str, &str)] = &[
    ("ai-upscaler-cache", "neural-upscaler-cache"),
    ("log-ai-upscaler", "log-neural-upscaler"),
];

/// Values that are called otherwise now: (name, value, new value). Under a setting's present name it
/// holds for its old names (`RENAMED`) too, under an old name only for that one.
const RENAMED_VALUES: &[(&str, &str, &str)] = &[
    ("start-in-original-look", "true", "software"),
    ("start-in-original-look", "false", "improved"),
    ("neural-upscaler-model", "nomos", "plksr"),
];

/// Values of a setting that are now a value of it and one of a second setting: (name, value, new
/// value, second setting, its value), also for a value `RENAMED_VALUES` gives. The second
/// setting's own value wins when a file gives it.
const SPLIT_VALUES: &[(&str, &str, &str, &str, &str)] = &[
    ("start-look", "software", "original", "original-look", "software"),
    ("start-look", "hardware", "original", "original-look", "hardware"),
    // The model was the upscaler's own value; off chose none (empty: the default).
    ("neural-upscaler", "off", "false", "neural-upscaler-model", ""),
    ("neural-upscaler", "nomos", "true", "neural-upscaler-model", "plksr"),
    ("neural-upscaler", "nerve", "true", "neural-upscaler-model", "nerve"),
    ("neural-upscaler", "span", "true", "neural-upscaler-model", "span"),
];

/// The player's file's opening comment.
const HEADER: &str = "\
; Gorky 17 for macOS: your settings
;
; The game and the launcher write this file: every setting, with what it does and its
; default. A setting left empty (or left out) takes its default, so it follows the game's
; defaults as they change, and a new feature comes on by itself; only a setting you change
; gets a value, and keeps it until you revert it. Change one here or in the launcher, then
; start the game. true turns an improvement of the port on; false brings back the original
; game's behaviour; emptying a value goes back to the default. Comments of your own are not
; kept. Each setting is also a command-line switch, which wins over this file: --name (true),
; --no-name (false) or --name VALUE. What the game remembers itself (window, options menu) is
; in Registry.ini.
";

impl Setting {
    /// Its name for people: `smooth-camera` becomes "Smooth camera".
    pub fn label(&self) -> String {
        let words: Vec<String> = self
            .name
            .split('-')
            .map(|w| match w {
                "msaa" | "smaa" | "fps" => w.to_ascii_uppercase(),
                "vsync" => "VSync".into(),
                _ => w.into(),
            })
            .collect();
        let text = words.join(" ");
        let mut chars = text.chars();
        chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
    }

    /// Its `value` for people: an upscaler's model with how good and how fast it is.
    pub fn value_label(&self, value: &'static str) -> &'static str {
        upscaler::model(value).filter(|_| self.name == "neural-upscaler-model").map_or(value, |m| m.label)
    }
}

/// Whether a value is an on-or-off setting's.
pub fn is_switch(value: &str) -> bool {
    matches!(value, "true" | "false")
}

/// The setting `name` (without dashes).
pub fn setting(name: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.name == name)
}

/// The default of the setting `name` (without dashes).
pub fn default(name: &str) -> Option<&'static str> {
    setting(name).map(|s| s.default)
}

/// Every setting and its default, in the table's order.
pub fn defaults() -> Vec<(&'static str, &'static str)> {
    SETTINGS.iter().map(|s| (s.name, s.default)).collect()
}

/// The `value` the setting `name` has when it is given as `given`, its own or an old name.
fn new_value<'a>(given: &str, name: &str, value: &'a str) -> &'a str {
    RENAMED_VALUES.iter().find(|v| (v.0 == given || v.0 == name) && v.1 == value).map_or(value, |v| v.2)
}

/// The settings in a settings file's text: (name, value), an old name as its new one
/// (`RENAMED`), an old value as its new ones (`RENAMED_VALUES`, `SPLIT_VALUES`), and the lines that are no setting.
pub fn parse(text: &str) -> (Vec<(&str, &str)>, Vec<String>) {
    let (settings, problems) = parse_lines(text);
    let given = |name: &str| settings.iter().any(|&(n, _)| n == name);
    let has_value = |name: &str| settings.iter().any(|&(n, v)| n == name && !v.is_empty());
    let renamed = settings
        .iter()
        .filter_map(|&(name, value)| match RENAMED.iter().find(|r| r.0 == name) {
            Some(&(_, new)) if given(new) => None,
            Some(&(_, new)) => Some((new, new_value(name, new, value))),
            None => Some((name, new_value(name, name, value))),
        })
        .flat_map(|(name, value)| match SPLIT_VALUES.iter().find(|v| (v.0, v.1) == (name, value)) {
            Some(&(_, _, new, second, its)) => [Some((name, new)), (!has_value(second)).then_some((second, its))],
            None => [Some((name, value)), None],
        })
        .flatten()
        .collect();
    (renamed, problems)
}

/// The settings in a settings file's text as written: (name, value), and the lines that are no
/// setting.
fn parse_lines(text: &str) -> (Vec<(&str, &str)>, Vec<String>) {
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

/// A settings file's text written from the table: each section with its description, each
/// setting with its description and its default, and the value `value` gives it, empty for one the
/// player hasn't changed (so it follows a later version's default); then `others`, the settings
/// this version doesn't know, as they were.
pub fn file_text(value: impl Fn(&str) -> String, others: &[(String, String)]) -> String {
    let mut out = String::from(HEADER);
    // A description as comment lines, its words wrapped at `WIDTH` columns.
    const WIDTH: usize = 96;
    let comment = |out: &mut String, text: &str| {
        let mut line = String::new();
        for word in text.split_whitespace() {
            if !line.is_empty() && line.len() + 1 + word.len() > WIDTH {
                out.push_str(&format!("; {line}\n"));
                line.clear();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            out.push_str(&format!("; {line}\n"));
        }
    };
    for section in SECTIONS {
        out.push_str(&format!("\n\n[{}]\n", section.name));
        if !section.description.is_empty() {
            comment(&mut out, section.description);
        }
        for s in SETTINGS.iter().filter(|s| s.section == section.name) {
            let v = value(s.name);
            out.push('\n');
            comment(&mut out, s.description);
            if !s.default.is_empty() {
                out.push_str(&format!("; (default: {})\n", s.default));
            }
            if v.is_empty() {
                out.push_str(&format!("{} =\n", s.name));
            } else {
                out.push_str(&format!("{} = {v}\n", s.name));
            }
        }
    }
    if !others.is_empty() {
        out.push_str("\n\n[Other]\n; Settings this version of the game doesn't know (a newer version's?), kept as they were.\n");
        for (name, v) in others {
            out.push_str(&format!("{name} = {v}\n"));
        }
    }
    out
}

/// The player's settings file at `path`: the switches it gives (the settings that differ from
/// their defaults) and a warning for each line the game cannot use. Without it, the values of
/// `legacy` (the settings file of older versions, in the project's root), if there is one. With
/// `write`, the file is written from the table with those values when it differs (or is missing).
pub fn player(path: &Path, legacy: &Path, write: bool) -> (Vec<String>, Vec<String>) {
    let document = Document::open(path, legacy);
    let mut out = Vec::new();
    let mut problems = document.problems();
    for s in SETTINGS.iter().filter(|s| !LAUNCHER_ONLY.contains(&s.name)) {
        let v = document.get(s.name);
        if v == s.default {
            continue;
        }
        out.extend(as_switch(s.name, &v));
    }
    if write && document.is_stale() {
        if let Err(e) = document.save() {
            problems.push(format!("could not write it: {e}"));
        }
    }
    (out, problems)
}

/// The switches the settings file at `file` gives, read as a replay's (`--settings FILE`): a
/// feature it leaves out is off. Without the file, every feature off.
pub fn read(file: &Path) -> (Vec<String>, Vec<String>) {
    match std::fs::read_to_string(file) {
        Ok(text) => switches(&text),
        Err(_) => original(),
    }
}

/// The switches of no settings file (`--no-settings`): every feature off.
pub fn original() -> (Vec<String>, Vec<String>) {
    switches("")
}

/// The switches a settings file's text gives, read as a replay's: only the settings that differ
/// from the defaults (the others change nothing), each checked against its default's kind,
/// `--no-name` for each on-or-off setting the file leaves out or empty and `--name VALUE` for
/// each `ORIGINAL_VALUES` setting it leaves out or empty.
pub fn switches(text: &str) -> (Vec<String>, Vec<String>) {
    let (settings, mut problems) = parse(text);
    let given = |name: &str| settings.iter().any(|&(n, v)| n == name && !v.is_empty());
    let mut out: Vec<String> =
        defaults().into_iter().filter(|&(name, d)| d == "true" && !given(name) && !LAUNCHER_ONLY.contains(&name)).map(|(name, _)| format!("--no-{name}")).collect();
    for &(name, value) in ORIGINAL_VALUES.iter().filter(|&&(name, _)| !given(name)) {
        out.extend([format!("--{name}"), value.to_string()]);
    }
    for (name, value) in settings {
        let switch = is_switch(value);
        match default(name) {
            None => problems.push(format!("no setting named {name}")),
            _ if value.is_empty() || LAUNCHER_ONLY.contains(&name) => {}
            Some(d) if d == value => {}
            Some(d) if is_switch(d) != switch => {
                let kind = if switch { "a value such as" } else { "true or false, not" };
                problems.push(format!("{name} takes {kind} {}", if switch { d } else { value }));
            }
            Some(_) => out.extend(as_switch(name, value)),
        }
    }
    (out, problems)
}

/// The setting `name` with `value` as a switch: `--name`, `--no-name` or `--name VALUE`.
fn as_switch(name: &str, value: &str) -> Vec<String> {
    match value {
        "true" => vec![format!("--{name}")],
        "false" => vec![format!("--no-{name}")],
        _ => vec![format!("--{name}"), value.to_string()],
    }
}

/// The command line `args` with old names and values as `parse` reads them in a file: a renamed
/// setting's switch as its new one, an old value as its new ones.
pub fn with_new_names(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = args.iter().peekable();
    while let Some(arg) = rest.next() {
        let Some(switch) = arg.strip_prefix("--") else {
            out.push(arg.clone());
            continue;
        };
        let (no, old) = switch.strip_prefix("no-").map_or(("", switch), |name| ("no-", name));
        let name = RENAMED.iter().chain(RENAMED_SWITCHES).find(|r| r.0 == old).map_or(old, |r| r.1);
        let after = rest.peek().filter(|a| no.is_empty() && !a.starts_with("--"));
        let given = after.map_or(if no.is_empty() { "true" } else { "false" }, |a| a.as_str());
        let value = new_value(old, name, given);
        let split = SPLIT_VALUES.iter().find(|v| (v.0, v.1) == (name, value));
        if split.is_none() && value == given {
            out.push(format!("--{no}{name}"));
            continue;
        }
        if after.is_some() {
            rest.next();
        }
        out.extend(as_switch(name, split.map_or(value, |v| v.2)));
        if let Some(&(.., second, its)) = split
            && !its.is_empty()
            && !args.contains(&format!("--{second}"))
        {
            out.extend(as_switch(second, its));
        }
    }
    out
}

/// Whether the on-or-off setting `switch` (`--name`) is on in `args`: the first of `--name` and
/// `--no-name`, else the default.
pub fn on(args: &[String], switch: &str) -> bool {
    let name = switch.trim_start_matches("--");
    let off = format!("--no-{name}");
    match args.iter().find(|a| *a == switch || **a == off) {
        Some(a) => a == switch,
        None => default(name).unwrap_or_else(|| panic!("{switch}: no such setting")) == "true",
    }
}

/// The value setting `switch` (`--name VALUE`) in `args`, read by `parse`: the first given, else
/// the default; a value its kind or `parse` refuses is reported and the default taken instead.
pub fn value<T>(args: &[String], switch: &str, parse: impl Fn(&str) -> Option<T>) -> T {
    let name = switch.trim_start_matches("--");
    let default = default(name).unwrap_or_else(|| panic!("{switch}: no such setting"));
    let accepts = |v: &str| kind(name).accepts(v);
    if let Some(given) = args.iter().position(|a| a == switch).and_then(|i| args.get(i + 1)) {
        match parse(given).filter(|_| accepts(given)) {
            Some(v) => return v,
            None => eprintln!("gorky17: warning: {switch} {given}: not a valid value; using {default}"),
        }
    }
    parse(default).filter(|_| accepts(default)).unwrap_or_else(|| panic!("settings: {name} = {default} is not a valid value"))
}

/// Every setting with its value in force in `args` (the command line and the settings file's
/// switches, else the default), as a settings file.
pub fn effective(args: &[String]) -> String {
    let mut out = String::from("; The settings in force when this battle was recorded: every setting, as the game read it.\n");
    for (name, default) in defaults().into_iter().filter(|(name, _)| !LAUNCHER_ONLY.contains(name)) {
        let switch = format!("--{name}");
        let current = if is_switch(default) { on(args, &switch).to_string() } else { value(args, &switch, |v| Some(v.to_string())) };
        out.push_str(&format!("{name} = {current}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_whole() {
        let mut names: Vec<_> = SETTINGS.iter().map(|s| s.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), SETTINGS.len(), "a setting is listed twice");
        for s in SETTINGS {
            // Only a folder may be empty by default: none chosen until the player picks it.
            assert!((!s.default.is_empty() || matches!(s.kind, Kind::Folder)) && !s.description.trim().is_empty(), "{}: a default and a description", s.name);
            assert!(SECTIONS.iter().any(|x| x.name == s.section), "{}: no section {}", s.name, s.section);
        }
        for (name, _) in ORIGINAL_VALUES {
            assert!(default(name).is_some_and(|d| !is_switch(d)), "ORIGINAL_VALUES: {name} is no value setting");
        }
        assert_eq!(setting("smooth-camera").unwrap().label(), "Smooth camera");
        assert_eq!(setting("msaa").unwrap().label(), "MSAA");
        let text = file_text(|_| String::new(), &[]);
        let names: Vec<_> = parse(&text).0.into_iter().map(|(n, v)| { assert!(v.is_empty(), "{n}: an unchanged setting is written empty"); n }).collect();
        assert_eq!(names, SETTINGS.iter().map(|s| s.name).collect::<Vec<_>>(), "the file lists every setting, in order");
    }

    #[test]
    fn settings_become_switches() {
        let text = "; a comment\n[Widescreen]\nwide-menu = false\nfluid-blood = true\nfps = true\n\n[Gameplay]\nenemy-health = 1.5\nenemy-gap = 0\nmsaa =\nrender-scale = off\nbroken line\n= 3\nno-such = 1\nwidescreen = 800\nmsaa = true\n";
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
        assert_eq!(off.len(), defaults().iter().filter(|&&(n, d)| d == "true" && !LAUNCHER_ONLY.contains(&n)).count() + 2 * ORIGINAL_VALUES.len(), "every feature off");
        assert_eq!(value(&off, "--keep-replays", |v| v.parse::<usize>().ok()), 0, "no file: every replay kept");
        let mut args: Vec<String> = vec!["--stun-resistance".into()];
        args.extend(off);
        assert!(on(&args, "--stun-resistance") && !on(&args, "--aggressive-enemies"), "the command line wins over the file");
    }

    #[test]
    fn features_left_out_of_a_replays_file_are_off() {
        let (switches, problems) = switches("fluid-blood = true\nstun-resistance =\n");
        assert!(problems.is_empty(), "{problems:?}");
        let mut expected: Vec<String> =
            defaults().into_iter().filter(|&(n, d)| d == "true" && n != "fluid-blood" && !LAUNCHER_ONLY.contains(&n)).map(|(n, _)| format!("--no-{n}")).collect();
        expected.extend(ORIGINAL_VALUES.iter().flat_map(|&(name, value)| [format!("--{name}"), value.to_string()]));
        assert_eq!(switches, expected, "every improvement but the one turned on, the empty one too; no opt-in; a left-out value only from ORIGINAL_VALUES");
        assert!(!super::switches("keep-replays = 5\n").0.iter().any(|s| s == "0"), "a file that gives the value keeps it");
    }

    #[test]
    fn old_names_are_read_as_the_new_ones() {
        for (old, new) in RENAMED {
            assert!(setting(old).is_none() && setting(new).is_some(), "RENAMED: {old} -> {new}");
        }
        let (settings, problems) = parse("soundtrack = false\nbetter-decoy = false\nweaker-decoy = true\n");
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(settings, [("high-quality-soundtrack", "false"), ("weaker-decoy", "true")], "the new name wins when both are given");
        assert!(switches("soundtrack = true\n").0.iter().all(|s| s != "--no-high-quality-soundtrack"), "a replay's old name keeps its feature");
        assert_eq!(parse("start-in-original-look = true\n").0, [("start-look", "original"), ("original-look", "software")], "the old name's value as the new one says it");
        assert_eq!(parse("start-look = hardware\n").0, [("start-look", "original"), ("original-look", "hardware")], "an old value as the two settings say it");
        assert_eq!(parse("start-look = hardware\noriginal-look = software\n").0, [("start-look", "original"), ("original-look", "software")], "the second setting's own value wins");
        assert_eq!(parse("ai-upscaler = span\n").0, [("neural-upscaler", "true"), ("neural-upscaler-model", "span")], "the model was the switch's value");
        assert_eq!(parse("ai-upscaler = off\n").0, [("neural-upscaler", "false"), ("neural-upscaler-model", "")], "off chose no model");
        for old in ["neural-upscaler-model = nomos\n", "ai-upscaler-model = nomos\n"] {
            assert_eq!(parse(old).0, [("neural-upscaler-model", "plksr")], "the model's old name: {old}");
        }
        assert_eq!(parse("ai-upscaler = nomos\n").0, [("neural-upscaler", "true"), ("neural-upscaler-model", "plksr")], "the model's old name as the switch's value");
        let line = |line: &str| with_new_names(&line.split(' ').map(String::from).collect::<Vec<_>>()).join(" ");
        assert_eq!(line("--ai-upscaler nerve --no-ai-upscaled-textures --ai-upscaler-frame-rate 30 --fps"), "--neural-upscaler --neural-upscaler-model nerve --no-neural-upscaled-textures --neural-upscaler-frame-rate 30 --fps");
        assert_eq!(line("--ai-upscaler off --log-ai-upscaler --ai-upscaler-cache plan"), "--no-neural-upscaler --log-neural-upscaler --neural-upscaler-cache plan");
        assert_eq!(line("--neural-upscaler-model nomos --ai-upscaler-model nomos --fps"), "--neural-upscaler-model plksr --neural-upscaler-model plksr --fps");
        assert_eq!(line("--ai-upscaler nomos"), "--neural-upscaler --neural-upscaler-model plksr");
        assert_eq!(line("--start-in-original-look --no-blood-mist"), "--start-look original --original-look software --no-fluid-blood");
        assert_eq!(line("Game/gorky17.exe --neural-upscaler --neural-upscaler-model span --level 3"), "Game/gorky17.exe --neural-upscaler --neural-upscaler-model span --level 3", "new names stay as they are");
    }

    #[test]
    fn the_players_file_is_written_with_its_values() {
        let folder = std::env::temp_dir().join(format!("settings-player-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (path, legacy) = (folder.join("Saves.ini"), folder.join("Root.ini"));
        // No file: the defaults, and the file written.
        assert_eq!(player(&path, &legacy, true), (Vec::new(), Vec::new()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), file_text(|_| String::new(), &[]));
        // An older file: its values kept, the settings it lacks at their defaults, others kept.
        std::fs::write(&path, "msaa = 8\nfps = true\nlow-power =\nstun-resistance = true\nkeep-launcher-open = true\nfuture-thing = 3\n").unwrap();
        let (switches, problems) = player(&path, &legacy, false);
        assert!(switches.len() == 3 && switches.contains(&"--fps".into()) && switches.windows(2).any(|w| w == ["--msaa", "8"]), "left out or empty: the default, not off: {switches:?}");
        assert!(super::switches("keep-launcher-open = true\nlauncher-sounds = false\n").0.iter().all(|s| !s.contains("launcher")), "the launcher's own setting is not the game's");
        assert!(original().0.iter().all(|s| !s.contains("launcher")), "left out: the launcher's own setting is not the game's");
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(std::fs::read_to_string(&path).unwrap().starts_with("msaa = 8"), "not written without write");
        player(&path, &legacy, true);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("; (default: 4)\nmsaa = 8\n") && text.contains("\nfps = true\n") && text.contains("\nkeep-launcher-open = true\n") && text.contains("\nfuture-thing = 3\n"), "{text}");
        assert!(text.contains("; (default: true)\nstun-resistance = true\n") && text.contains("\nlow-power =\n"), "a value stays though it is the default, an empty one stays empty: {text}");
        // Set to its default's value a setting is still changed; reverted, it is empty again.
        let mut document = Document::open(&path, &legacy);
        assert!(document.is_changed("stun-resistance") && !document.is_changed("low-power"));
        document.set("msaa", "4");
        document.revert("stun-resistance");
        assert!(document.is_changed("msaa") && !document.is_changed("stun-resistance") && document.get("stun-resistance") == "true");
        document.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\nmsaa = 4\n") && text.contains("\nstun-resistance =\n"), "{text}");
        // The legacy file is read only while the player's is missing.
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&legacy, "turn-speed = 200\nmsaa = 4\n").unwrap();
        assert!(!Document::open(&path, &legacy).is_changed("msaa"), "the legacy file gave every setting a value: one at its default is no change");
        assert_eq!(player(&path, &legacy, false).0, ["--turn-speed", "200"].map(String::from));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn settings_are_read_with_their_defaults() {
        let args: Vec<String> = ["--no-wide-menu", "--wide-menu", "--enemy-health", "2", "--msaa", "3", "--turn-speed", "500", "--fps"].map(String::from).to_vec();
        assert!(!on(&args, "--wide-menu"), "the first place wins");
        assert!(on(&args, "--fluid-blood") && on(&args, "--fps") && !on(&args, "--low-power"));
        assert_eq!(value(&args, "--enemy-health", |v| v.parse::<f32>().ok()), 2.0);
        assert_eq!(value(&args, "--boss-health", |v| v.parse::<f32>().ok()), 1.0);
        let msaa = |v: &str| v.parse::<u32>().ok().filter(|v| [1, 2, 4, 8].contains(v));
        assert_eq!(value(&args, "--msaa", msaa), 4, "a value that isn't valid gives the default");
        assert_eq!(value(&args, "--turn-speed", |v| v.parse::<u32>().ok()), 125, "a value its kind refuses gives the default");
    }
}
