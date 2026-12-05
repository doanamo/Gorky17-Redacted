//! A settings file as the launcher shows and edits it: the tracked file's settings, in its
//! order, sections and comments, with the values a player's file gives. Saving rewrites only the
//! value of each setting's line and keeps every other line as it was; a setting the file lacks
//! (a file from before it existed) is added at the end of its section, with its comment.

use crate::{DEFAULTS, default, is_switch, parse, setting_line};
use std::path::{Path, PathBuf};

/// One setting as the tracked file lists it.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Its section (`Display`, `Gameplay`, ...).
    pub section: &'static str,
    /// Its name, as in the file and on the command line (`smooth-camera`).
    pub name: &'static str,
    /// Its comment for players, the lines joined (without the `;`).
    pub comment: String,
    /// Its default.
    pub default: &'static str,
}

impl Entry {
    /// Its name for people: `smooth-camera` becomes "Smooth camera".
    pub fn label(&self) -> String {
        let words: Vec<String> = self
            .name
            .split('-')
            .map(|w| match w {
                "msaa" | "fps" | "ai" => w.to_ascii_uppercase(),
                "vsync" => "VSync".into(),
                _ => w.into(),
            })
            .collect();
        let text = words.join(" ");
        let mut chars = text.chars();
        chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
    }
}

/// Every setting of the tracked file, with its section and comment.
pub fn entries() -> Vec<Entry> {
    let (mut section, mut comment, mut out) = ("", Vec::new(), Vec::new());
    for line in DEFAULTS.lines().map(str::trim) {
        if line.is_empty() {
            comment.clear();
        } else if let Some(text) = line.strip_prefix(';') {
            comment.push(text.trim());
        } else if line.starts_with('[') && line.ends_with(']') {
            section = &line[1..line.len() - 1];
            comment.clear();
        } else if let Some((name, value)) = setting_line(line) {
            out.push(Entry { section, name, comment: comment.join(" "), default: value });
            comment.clear();
        }
    }
    out
}

/// A player's settings file, open for editing.
pub struct Document {
    path: PathBuf,
    lines: Vec<String>,
}

impl Document {
    /// The file at `path`; a missing file starts as the tracked file (the defaults).
    pub fn open(path: &Path) -> std::io::Result<Document> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULTS.to_string(),
            Err(e) => return Err(e),
        };
        Ok(Document::from_text(path, &text))
    }

    fn from_text(path: &Path, text: &str) -> Document {
        Document { path: path.to_path_buf(), lines: text.lines().map(String::from).collect() }
    }

    /// Where the file is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The line of the setting `name`, if the file has it.
    fn line_of(&self, name: &str) -> Option<usize> {
        self.lines.iter().position(|l| {
            let l = l.trim();
            !l.starts_with(';') && !l.starts_with('#') && setting_line(l).is_some_and(|(n, _)| n == name)
        })
    }

    /// The value the file gives `name`, as the game reads it: a setting left out or empty is
    /// off (on or off), or the original game's value or the default (a value setting).
    pub fn get(&self, name: &str) -> String {
        let given = self.line_of(name).and_then(|i| setting_line(self.lines[i].trim()).map(|s| s.1.to_string())).filter(|v| !v.is_empty());
        given.unwrap_or_else(|| match default(name) {
            Some(d) if is_switch(d) => "false".into(),
            Some(d) => crate::ORIGINAL_VALUES.iter().find(|o| o.0 == name).map_or(d, |o| o.1).into(),
            None => String::new(),
        })
    }

    /// Gives `name` the value `value`: its line rewritten, or added to its section.
    pub fn set(&mut self, name: &str, value: &str) {
        if let Some(i) = self.line_of(name) {
            let indent: String = self.lines[i].chars().take_while(|c| c.is_whitespace()).collect();
            self.lines[i] = format!("{indent}{name} = {value}");
            return;
        }
        let Some(entry) = entries().into_iter().find(|e| e.name == name) else { return };
        let header = format!("[{}]", entry.section);
        // A blank line, the comment lines right above the setting in the tracked file, the setting.
        let tracked: Vec<&str> = DEFAULTS.lines().map(str::trim).collect();
        let at = tracked.iter().position(|l| !l.starts_with(';') && setting_line(l).is_some_and(|s| s.0 == name)).unwrap_or(0);
        let start = tracked[..at].iter().rposition(|l| !l.starts_with(';')).map_or(0, |p| p + 1);
        let mut new = vec![String::new()];
        new.extend(tracked[start..at].iter().map(|l| l.to_string()));
        new.push(format!("{name} = {value}"));
        match self.lines.iter().position(|l| l.trim() == header) {
            Some(h) => {
                // The end of the section: before the next one, without its blank lines.
                let next = self.lines[h + 1..].iter().position(|l| l.trim().starts_with('[')).map_or(self.lines.len(), |p| h + 1 + p);
                let end = (h + 1..next).rev().find(|&i| !self.lines[i].trim().is_empty()).map_or(h + 1, |i| i + 1);
                self.lines.splice(end..end, new);
            }
            None => {
                self.lines.extend([String::new(), header]);
                self.lines.extend(new);
            }
        }
    }

    /// The file's text.
    pub fn text(&self) -> String {
        let mut text = self.lines.join("\n");
        text.push('\n');
        text
    }

    /// Writes the file (a temporary file renamed over it, so a game starting meanwhile reads it
    /// whole).
    pub fn save(&self) -> std::io::Result<()> {
        let temporary = self.path.with_extension("ini.new");
        std::fs::write(&temporary, self.text())?;
        std::fs::rename(&temporary, &self.path)
    }

    /// The lines that are no setting the game knows, as the runtime warns of them.
    pub fn problems(&self) -> Vec<String> {
        let text = self.text();
        let (settings, mut problems) = parse(&text);
        problems.extend(settings.iter().filter(|s| default(s.0).is_none()).map(|s| format!("no setting named {}", s.0)));
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::switches;

    #[test]
    fn every_setting_has_a_section_and_comment() {
        let entries = entries();
        assert_eq!(entries.len(), crate::defaults().len());
        for e in &entries {
            assert!(!e.section.is_empty(), "{}: no section", e.name);
            assert!(!e.comment.is_empty(), "{}: no comment for players", e.name);
        }
        assert_eq!(entries.iter().find(|e| e.name == "smooth-camera").unwrap().label(), "Smooth camera");
        assert_eq!(entries.iter().find(|e| e.name == "msaa").unwrap().label(), "MSAA");
    }

    #[test]
    fn editing_keeps_the_rest_of_the_file() {
        let mut doc = Document::from_text(Path::new("x.ini"), DEFAULTS);
        doc.set("msaa", "8");
        doc.set("fps", "true");
        assert_eq!(doc.get("msaa"), "8");
        assert_eq!(doc.text().lines().count(), DEFAULTS.lines().count(), "only values change");
        assert_eq!(switches(&doc.text()).0, ["--msaa", "8", "--fps"].map(String::from));
        doc.set("msaa", default("msaa").unwrap());
        doc.set("fps", "false");
        assert_eq!(doc.text(), format!("{}\n", DEFAULTS.trim_end_matches('\n')), "back to the defaults, byte for byte");
    }

    #[test]
    fn a_setting_the_file_lacks_is_added_to_its_section() {
        let mut doc = Document::from_text(Path::new("x.ini"), "[Display]\nvsync = true\n\n[Battle]\nturn-speed = 200\n");
        assert_eq!(doc.get("low-power"), "false", "left out: off");
        assert_eq!(doc.get("keep-replays"), "0", "left out: the original's value");
        assert_eq!(doc.get("enemy-health"), default("enemy-health").unwrap(), "left out: the default");
        doc.set("low-power", "true");
        doc.set("keep-replays", "5");
        let text = doc.text();
        assert!(text.contains("vsync = true\n\n; "), "{text}");
        assert!(text.find("low-power = true").unwrap() < text.find("[Battle]").unwrap(), "{text}");
        assert!(text.trim_end().ends_with("[Replays]\n\n; How many of the newest replays are kept. When a battle starts, older ones are deleted before\n; its replay is written, except one written to in the last hour (another game may still be\n; recording it). 0 keeps every replay, as when this setting is left out.\nkeep-replays = 5"), "{text}");
        assert_eq!(doc.get("low-power"), "true");
        assert!(doc.problems().is_empty());
    }
}
