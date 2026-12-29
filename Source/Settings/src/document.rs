//! The player's settings file, open for reading and editing (the game and the launcher): the
//! values it gives, read with the player's file's rules (a setting left out or empty takes its
//! default), and the settings this version doesn't know. A setting with a value is changed, even
//! when the value equals the default, until `revert` takes the value away. Saving writes the whole
//! file from the table (`file_text`), so its descriptions and order are always this version's.

use crate::{SETTINGS, default, file_text, parse};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Document {
    path: PathBuf,
    /// The text the file holds now (empty when there is none).
    on_disk: String,
    /// The changed settings' values.
    values: HashMap<&'static str, String>,
    /// Settings this version doesn't know, as the file gives them.
    others: Vec<(String, String)>,
    /// The lines that are no setting.
    problems: Vec<String>,
}

impl Document {
    /// The file at `path`; while it is missing, the values of `legacy` (the root's settings file
    /// of older versions), if there is one, else the defaults. That file listed every setting with
    /// a value, so there only those that differ from the defaults are changes.
    pub fn open(path: &Path, legacy: &Path) -> Document {
        let on_disk = std::fs::read_to_string(path).unwrap_or_default();
        let from_legacy = !path.exists();
        let text = if from_legacy { std::fs::read_to_string(legacy).unwrap_or_default() } else { on_disk.clone() };
        let (settings, problems) = parse(&text);
        let mut values = HashMap::new();
        let mut others = Vec::new();
        for (name, value) in settings.into_iter().filter(|s| !s.1.is_empty()) {
            match SETTINGS.iter().find(|s| s.name == name) {
                Some(s) if from_legacy && value == s.default => {}
                Some(s) => {
                    values.insert(s.name, value.to_string());
                }
                None => others.push((name.to_string(), value.to_string())),
            }
        }
        Document { path: path.to_path_buf(), on_disk, values, others, problems }
    }

    /// Where the file is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The value of `name`: the file's, else its default.
    pub fn get(&self, name: &str) -> String {
        self.values.get(name).cloned().or_else(|| default(name).map(String::from)).unwrap_or_default()
    }

    /// Whether the player has given `name` a value, its default's too, and not reverted it.
    pub fn is_changed(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    /// Gives `name` the value `value`; an empty one (no folder chosen) reverts it.
    pub fn set(&mut self, name: &str, value: &str) {
        if value.is_empty() {
            self.revert(name);
        } else if let Some(s) = SETTINGS.iter().find(|s| s.name == name) {
            self.values.insert(s.name, value.to_string());
        }
    }

    /// Takes `name`'s value away: it follows its default again, a later version's too.
    pub fn revert(&mut self, name: &str) {
        self.values.remove(name);
    }

    /// The file's text as written from the table.
    pub fn text(&self) -> String {
        file_text(|name| self.values.get(name).cloned().unwrap_or_default(), &self.others)
    }

    /// Whether the file on disk differs from what saving would write (or is missing).
    pub fn is_stale(&self) -> bool {
        self.on_disk != self.text()
    }

    /// Writes the file (a temporary file renamed over it, so a game starting meanwhile reads it
    /// whole), creating its folder.
    pub fn save(&self) -> std::io::Result<()> {
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let temporary = self.path.with_extension("ini.new");
        std::fs::write(&temporary, self.text())?;
        std::fs::rename(&temporary, &self.path)
    }

    /// What the game warns of: lines that are no setting, settings it doesn't know, and values
    /// a setting doesn't take (the default is used instead).
    pub fn problems(&self) -> Vec<String> {
        let mut out = self.problems.clone();
        out.extend(self.others.iter().map(|(name, _)| format!("no setting named {name} (kept in the file)")));
        for (name, value) in &self.values {
            if !crate::kind(name).accepts(value) {
                out.push(format!("{name} = {value}: not a value it takes; using {}", default(name).unwrap_or_default()));
            }
        }
        out
    }
}
