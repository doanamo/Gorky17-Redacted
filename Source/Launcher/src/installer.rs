//! Extracts the game from GOG's Windows installer (`setup_gorky_17_<version>.exe` with its
//! `-1.bin` beside it) into a folder, without running the installer, through innoextract
//! (https://constexpr.org/innoextract/, e.g. `brew install innoextract`). GOG sells the game in
//! several languages, one per installer: every release has the same gorky17.exe, and the
//! installer's game files carry one language tag (en-US, pl-PL...), which is the one extracted.
//! The installer's own list of languages (de, en, es, fr, pl, ru) is only for its screens.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;

/// The folder made for the game when the folder chosen already holds files.
const SUBFOLDER: &str = "Gorky 17";

/// innoextract: on the PATH, else where Homebrew puts it (an app started from the Finder or the
/// Dock doesn't get the shell's PATH).
fn innoextract() -> Option<PathBuf> {
    let name = format!("innoextract{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    path.into_iter()
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from))
        .map(|dir| dir.join(&name))
        .find(|tool| tool.is_file())
}

/// Whether `folder` holds nothing but the Finder's .DS_Store.
fn is_empty(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|mut entries| entries.all(|e| e.is_ok_and(|e| e.file_name() == ".DS_Store")))
}

/// Where the game goes when `chosen` is picked: the folder itself while it is empty, else a new
/// `Gorky 17` in it (when that holds files too, an error).
pub fn target(chosen: &Path) -> Result<PathBuf, String> {
    if is_empty(chosen) {
        return Ok(chosen.to_path_buf());
    }
    let sub = chosen.join(SUBFOLDER);
    if !sub.exists() || is_empty(&sub) {
        return Ok(sub);
    }
    Err(format!("{} already holds files: choose an empty folder for the game.", sub.display()))
}

/// The language the installer's game files are tagged with, from `innoextract --list`'s lines
/// (` - "app/file" [en-US] (size)`): the most common tag, leaving out the installer's own
/// temporary files.
fn language(listing: &str) -> Option<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for line in listing.lines().filter(|l| !l.contains("[temp]")) {
        let tag = line.split('[').skip(1).filter_map(|s| s.split_once(']').map(|(t, _)| t)).find(|t| {
            let b = t.as_bytes();
            b.len() == 5 && b[2] == b'-' && b[..2].iter().all(u8::is_ascii_lowercase) && b[3..].iter().all(u8::is_ascii_uppercase)
        });
        if let Some(tag) = tag {
            *counts.entry(tag).or_default() += 1;
        }
    }
    counts.into_iter().max_by_key(|&(tag, n)| (n, std::cmp::Reverse(tag))).map(|(tag, _)| tag.to_string())
}

/// Runs innoextract with `args`: its standard output, or what went wrong.
fn run(tool: &Path, args: &[&std::ffi::OsStr]) -> Result<String, String> {
    let out = Command::new(tool).args(args).output().map_err(|e| format!("{}: {e}", tool.display()))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let error = String::from_utf8_lossy(&out.stderr);
    let error = error.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("no message").trim();
    Err(format!("innoextract failed: {error}"))
}

/// Extracts `installer` into `target` (made if missing); a note for the player, or what is wrong.
pub fn extract(installer: &Path, target: &Path) -> Result<String, String> {
    let tool = innoextract().ok_or("Extracting needs innoextract, which isn't installed. Install it (e.g. brew install innoextract) and try again.")?;
    let installer = installer.as_os_str();
    let listing = run(&tool, &["--gog".as_ref(), "--list".as_ref(), installer])?;
    let language = language(&listing).ok_or("This installer has no game files tagged with a language: is it GOG's Gorky 17 installer?")?;
    std::fs::create_dir_all(target).map_err(|e| format!("{}: {e}", target.display()))?;
    run(&tool, &["--gog".as_ref(), "--silent".as_ref(), "--language".as_ref(), language.as_ref(), "-d".as_ref(), target.as_os_str(), installer])?;
    if !target.join("gorky17.exe").is_file() {
        return Err(format!("The installer was extracted into {}, but it holds no gorky17.exe: is it GOG's Gorky 17 installer?", target.display()));
    }
    Ok(format!("Extracted the game ({language}) into {}.", target.display()))
}

/// Extracts on a thread of its own (it takes a while); the result comes on the channel.
pub fn start(installer: PathBuf, target: PathBuf) -> mpsc::Receiver<Result<String, String>> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(extract(&installer, &target));
    });
    receive
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_language() {
        let listing = " - \"tmp/setup.dll\" [temp] [en-US]\n - \"app/gorky17.exe\"\n - \"app/dat/a.dat\" [pl-PL] (1 MiB)\n - \"app/dat/b.dat\" [pl-PL]\n - \"app/x\" [en-US]\n";
        assert_eq!(language(listing).as_deref(), Some("pl-PL"));
        assert_eq!(language(" - \"app/gorky17.exe\" (2 MiB)\n"), None);
    }

    #[test]
    fn picks_the_target() {
        let folder = std::env::temp_dir().join(format!("launcher-target-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(".DS_Store"), b"").unwrap();
        let empty = target(&folder);
        std::fs::write(folder.join("notes.txt"), b"").unwrap();
        let beside = target(&folder);
        std::fs::create_dir(folder.join(SUBFOLDER)).unwrap();
        std::fs::write(folder.join(SUBFOLDER).join("gorky17.exe"), b"").unwrap();
        let full = target(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(empty, Ok(folder.clone()));
        assert_eq!(beside, Ok(folder.join(SUBFOLDER)));
        assert!(full.is_err());
    }
}
