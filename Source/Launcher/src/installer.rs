//! Extracts the game from GOG's Windows installer (`setup_gorky_17_<version>.exe` with its
//! `-1.bin` beside it) into the chosen game folder, or the project's `Game/` (git-ignored) while
//! none is chosen, without running the installer, through innoextract
//! (https://constexpr.org/innoextract/, e.g. `brew install innoextract`). GOG sells the game in
//! several languages, one per installer: every release has the same gorky17.exe, and the
//! installer's game files carry one language tag (en-US, pl-PL...), which is the one extracted.
//! The installer's own list of languages (de, en, es, fr, pl, ru) is only for its screens.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;

/// Where the game is extracted while no game folder is chosen, in the project's folder (as the
/// setting game-folder names it).
const FOLDER: &str = "Game";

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

/// Where the game goes: the `chosen` game folder (a setting's value, from the project's `root` or
/// a full path), or `Game` in the root while none is chosen.
pub fn folder(root: &Path, chosen: &str) -> PathBuf {
    let chosen = chosen.trim();
    root.join(if chosen.is_empty() { FOLDER } else { chosen })
}

/// That folder when the game can be extracted there: missing or empty (a game already there is
/// never overwritten).
pub fn target(root: &Path, chosen: &str) -> Result<PathBuf, String> {
    let folder = folder(root, chosen);
    if !folder.exists() || is_empty(&folder) {
        return Ok(folder);
    }
    Err(format!("{} is not an empty folder: choose an empty one (Browse…) to extract the game there.", folder.display()))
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
    Ok(format!("Extracted the game ({}) into {}.", settings::release::language_name(&language), target.display()))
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
        let root = std::env::temp_dir().join(format!("launcher-target-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let missing = target(&root, "");
        std::fs::create_dir(root.join(FOLDER)).unwrap();
        std::fs::write(root.join(FOLDER).join(".DS_Store"), b"").unwrap();
        let empty = target(&root, "");
        std::fs::write(root.join(FOLDER).join("gorky17.exe"), b"").unwrap();
        let full = target(&root, "");
        // The chosen folder is the one that counts, whatever `Game` holds.
        let other = root.join("Other");
        std::fs::create_dir(&other).unwrap();
        let chosen = [target(&root, "Other"), target(&root, &other.to_string_lossy())];
        std::fs::write(other.join("gorky17.exe"), b"").unwrap();
        let chosen_full = target(&root, "Other");
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(missing, Ok(root.join(FOLDER)));
        assert_eq!(empty, Ok(root.join(FOLDER)));
        assert!(full.is_err());
        assert_eq!(chosen, [Ok(other.clone()), Ok(other)]);
        assert!(chosen_full.is_err());
    }
}
