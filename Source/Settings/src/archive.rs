//! The game's archives (`dat/common/*.dat`, `dat/<location>/*.dat`; not a setting, but read by the
//! launcher and the runtime alike), read from the player's game folder: a 32-byte header
//! that starts with the file count, then 128 bytes a file (offset, size, time, name).

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// One of the game's archives: its files by name, read one at a time (other.dat is large).
pub struct Archive {
    /// Its path, for messages.
    pub name: String,
    file: std::fs::File,
    files: HashMap<String, (u32, u32)>,
}

impl Archive {
    /// Opens the archive at `path` and reads its table; Err: what is wrong, for the player.
    pub fn open(path: &Path) -> Result<Archive, String> {
        let wrong = |what: &dyn std::fmt::Display| format!("Cannot read {}: {what}.", path.display());
        let mut file = std::fs::File::open(path).map_err(|e| wrong(&e))?;
        let mut header = [0; 32];
        file.read_exact(&mut header).map_err(|e| wrong(&e))?;
        let count = u32_at(&header, 0).unwrap_or(0) as u64;
        let mut table = Vec::new();
        (&mut file).take(count * 128).read_to_end(&mut table).map_err(|e| wrong(&e))?;
        if count == 0 || table.len() as u64 != count * 128 {
            return Err(wrong(&"it is not one of the game's archives"));
        }
        let files = table.chunks_exact(128).filter_map(|entry| {
            let name = entry[16..].split(|&b| b == 0).next()?;
            Some((String::from_utf8_lossy(name).to_lowercase(), (u32_at(entry, 0)?, u32_at(entry, 4)?)))
        });
        Ok(Archive { name: path.display().to_string(), files: files.collect(), file })
    }

    /// Its files' names, in lower case, in alphabetical order.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = self.files.keys().filter(|n| !n.is_empty()).cloned().collect();
        names.sort();
        names
    }

    /// The file `name` (in lower case).
    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let &(offset, size) = self.files.get(name).ok_or_else(|| format!("{} holds no {name}.", self.name))?;
        let mut data = Vec::new();
        let read = self.file.seek(SeekFrom::Start(offset.into())).and_then(|_| (&mut self.file).take(size.into()).read_to_end(&mut data));
        match read {
            Ok(length) if length == size as usize => Ok(data),
            Ok(_) => Err(format!("{} is cut short.", self.name)),
            Err(e) => Err(format!("Cannot read {}: {e}.", self.name)),
        }
    }
}

/// The little-endian number at `at`; none past the end.
pub fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
