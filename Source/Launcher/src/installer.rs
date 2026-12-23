//! Extracts the game from GOG's Windows installer (`setup_gorky_17_<version>.exe` with its
//! `-1.bin` beside it) into the chosen game folder, or the project's `Game/` (git-ignored) while
//! none is chosen, without running the installer, through innoextract
//! (https://constexpr.org/innoextract/, e.g. `brew install innoextract`). GOG sells the game in
//! several languages, one per installer: every release has the same gorky17.exe, and the
//! installer's game files carry one language tag (en-US, pl-PL...), which is the one extracted.
//! The installer's own list of languages (de, en, es, fr, pl, ru) is only for its screens.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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

/// Reads the percentages out of innoextract's progress bar (`[===>    ] 42.3%  350 MiB/s`, drawn
/// anew over itself), given in pieces of any size.
#[derive(Default)]
struct Percentages {
    /// The number being read.
    number: String,
}

impl Percentages {
    /// The last percentage that ends in `piece`, as a fraction.
    fn read(&mut self, piece: &[u8]) -> Option<f32> {
        let mut last = None;
        for &byte in piece {
            match byte {
                b'0'..=b'9' | b'.' => self.number.push(byte as char),
                b'%' => last = self.number.parse::<f32>().ok().map(|p| (p / 100.0).clamp(0.0, 1.0)).or(last),
                _ => {}
            }
            if !matches!(byte, b'0'..=b'9' | b'.') {
                self.number.clear();
            }
        }
        last
    }
}

/// Runs innoextract with `args`, giving each piece of its standard output to `read` as it comes;
/// what went wrong.
fn run(tool: &Path, args: &[&std::ffi::OsStr], mut read: impl FnMut(&[u8])) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("{}: {e}", tool.display());
    let mut child = Command::new(tool).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(failed)?;
    let (mut out, mut err) = (child.stdout.take().expect("piped"), child.stderr.take().expect("piped"));
    // Its errors are read on a thread of their own: a full pipe would stop it.
    let errors = std::thread::spawn(move || {
        let mut errors = Vec::new();
        let _ = err.read_to_end(&mut errors);
        errors
    });
    let mut piece = [0; 4096];
    loop {
        match out.read(&mut piece) {
            Ok(0) => break,
            Ok(n) => read(&piece[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed(e));
            }
        }
    }
    let status = child.wait().map_err(failed)?;
    if status.success() {
        return Ok(());
    }
    let errors = errors.join().unwrap_or_default();
    let error = String::from_utf8_lossy(&errors);
    let error = error.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("no message").trim();
    Err(format!("innoextract failed: {error}"))
}

/// Extracts `installer` into `target` (made if missing), telling `progress` how far it is (0 to 1);
/// a note for the player, or what is wrong.
fn extract(installer: &Path, target: &Path, mut progress: impl FnMut(f32)) -> Result<String, String> {
    let tool = innoextract().ok_or("Extracting needs innoextract, which isn't installed. Install it (e.g. brew install innoextract) and try again.")?;
    let installer = installer.as_os_str();
    let mut listing = Vec::new();
    run(&tool, &["--gog".as_ref(), "--list".as_ref(), installer], |piece| listing.extend_from_slice(piece))?;
    let language = language(&String::from_utf8_lossy(&listing)).ok_or("This installer has no game files tagged with a language: is it GOG's Gorky 17 installer?")?;
    std::fs::create_dir_all(target).map_err(|e| format!("{}: {e}", target.display()))?;
    // --silent leaves its progress bar out unless it is asked for.
    let mut percentages = Percentages::default();
    let args = ["--gog".as_ref(), "--silent".as_ref(), "--progress=1".as_ref(), "--color=0".as_ref(), "--language".as_ref(), language.as_ref(), "-d".as_ref(), target.as_os_str(), installer];
    run(&tool, &args, |piece| {
        if let Some(fraction) = percentages.read(piece) {
            progress(fraction);
        }
    })?;
    if !target.join("gorky17.exe").is_file() {
        return Err(format!("The installer was extracted into {}, but it holds no gorky17.exe: is it GOG's Gorky 17 installer?", target.display()));
    }
    Ok(format!("Extracted the game ({}) into {}", settings::release::language_name(&language), target.display()))
}

/// What the extracting thread tells.
enum Message {
    /// How far it is, 0 to 1.
    Progress(f32),
    Done(Result<String, String>),
}

/// An extraction running on a thread of its own (it takes a while).
pub struct Extraction {
    receive: mpsc::Receiver<Message>,
    /// The folder it extracts into.
    pub target: PathBuf,
    /// How far it is, 0 to 1.
    pub progress: f32,
}

impl Extraction {
    pub fn start(installer: PathBuf, target: PathBuf) -> Extraction {
        let (send, receive) = mpsc::channel();
        let folder = target.clone();
        std::thread::spawn(move || {
            let result = extract(&installer, &folder, |fraction| {
                let _ = send.send(Message::Progress(fraction));
            });
            let _ = send.send(Message::Done(result));
        });
        Extraction { receive, target, progress: 0.0 }
    }

    /// Takes in how far the extraction is; once it has ended, its result.
    pub fn poll(&mut self) -> Option<Result<String, String>> {
        loop {
            match self.receive.try_recv() {
                Ok(Message::Progress(fraction)) => self.progress = fraction,
                Ok(Message::Done(result)) => return Some(result),
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => return Some(Err("The extraction stopped unexpectedly.".into())),
            }
        }
    }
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
    fn reads_the_percentages() {
        let mut percentages = Percentages::default();
        assert_eq!(percentages.read(b"\r\x1b[K[>      ]  0.0%   109 MiB/s\r\x1b[K[==>    ] 25.0%   364 MiB/s"), Some(0.25));
        // A number cut in two by the end of a piece.
        assert_eq!(percentages.read(b"\r\x1b[K[===>   ] 5"), None);
        assert_eq!(percentages.read(b"0.0% "), Some(0.5));
        assert_eq!(percentages.read(b"  300 MiB/s\r\x1b[K"), None);
    }

    #[cfg(unix)]
    #[test]
    fn runs_a_tool() {
        let run_shell = |script: &str| {
            let mut out = Vec::new();
            run(Path::new("/bin/sh"), &["-c".as_ref(), script.as_ref()], |piece| out.extend_from_slice(piece)).map(|()| out)
        };
        assert_eq!(run_shell("echo out; echo note >&2"), Ok(b"out\n".to_vec()));
        assert_eq!(run_shell("echo first >&2; echo last >&2; exit 1"), Err("innoextract failed: last".into()));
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
