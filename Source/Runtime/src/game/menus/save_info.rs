//! save_info.rs: a file `N.sav.txt` beside each save the game writes to a slot
//! (`SaveGame\N.sav`), so the launcher's Saves tab can show what the save itself doesn't tell
//! it.
//!
//! **The original** writes a save with `save_game(path, name)` (`f_00472020`): the save menu's
//! slots, the quick save (quick_save.rs) and the battle autosave (`battle.sav`, as a battle is
//! entered). The save holds the name typed for it (its first line), but not when or by which
//! build it was written (the file's time changes when it is copied).
//!
//! The save's picture, `N.bmp`, is the screen shrunk to 213×160 (4:3: the middle of a widescreen
//! picture) by `capture_menu_thumbnail` (`f_004133c0`), as the menu is entered in a running game
//! and before a quick save; the load menu draws it at that size.
//!
//! **Here** `save_game` is hooked: after the original, a numbered slot's `N.sav.txt` gets the
//! local time it was saved and the build (`built` and `commit` from `Build.txt`
//! beside the program, as battle replays record it), and `N.wide.bmp` the screen as it was when
//! the picture was taken, at the game's size (640×480, wider in widescreen; without the panel's
//! layer), kept by a hook on `capture_menu_thumbnail` before the original shrinks it. The game
//! never reads either: it only probes its saves by name. Both are written whole (a temporary
//! file renamed).

use bridge::menu::save_game;
use bridge::{Flow, GameStr};

/// The screen as `capture_menu_thumbnail` last found it, and its width.
static SCREEN: std::sync::Mutex<Option<(Vec<u16>, usize)>> = std::sync::Mutex::new(None);

/// Hook on `capture_menu_thumbnail`: keeps the screen at its full size, then the original.
pub fn capture() -> Flow {
    *SCREEN.lock().unwrap() = crate::platform::ddraw::shown_picture();
    Flow::RunOriginal
}

/// Hook on `save_game`: the original, then the save's `.sav.txt` and `.wide.bmp`.
pub fn save(path: GameStr, name: GameStr) -> Flow {
    save_game::original(path, name);
    let windows_path = path.to_string_lossy();
    // Only the slots the load menu shows (not the battle autosave, battle.sav).
    let slot = windows_path.rsplit('\\').next().and_then(|f| f.strip_suffix(".sav")).is_some_and(|n| n.parse::<u32>().is_ok());
    if !slot {
        return Flow::Done(());
    }
    let Some(file) = crate::state().files.host_path(&windows_path) else {
        eprintln!("gorky17: save info: no {windows_path} after saving");
        return Flow::Done(());
    };
    let date = crate::platform::clock::mac_local_time();
    let saved = format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", date.year, date.month, date.day, date.hour, date.minute, date.second);
    let (built, commit) = build();
    let text = format!("# Gorky 17 save information (the launcher's Saves tab shows it)\nsaved {saved}\nbuilt {built}\ncommit {commit}\nport-version {}\n", settings::VERSION);
    let info = file.with_extension("sav.txt");
    let temporary = file.with_extension("sav.txt.tmp");
    if std::fs::write(&temporary, text).and_then(|_| std::fs::rename(&temporary, &info)).is_err() {
        eprintln!("gorky17: save info: cannot write {}", info.display());
    }
    if let Some((picture, width)) = SCREEN.lock().unwrap().as_ref() {
        let wide = file.with_extension("wide.bmp");
        let temporary = file.with_extension("wide.bmp.tmp");
        if crate::platform::mac::display::save_bmp_sized(&temporary, picture, *width).and_then(|_| std::fs::rename(&temporary, &wide)).is_err() {
            eprintln!("gorky17: save info: cannot write {}", wide.display());
        }
    }
    Flow::Done(())
}

/// The program's build: when it was built and from which commit (`Build.txt` beside the program,
/// written by BuildGame.sh; "unknown" when missing).
pub fn build() -> (String, String) {
    let info = std::env::current_exe().ok().and_then(|e| std::fs::read_to_string(e.with_file_name("Build.txt")).ok()).unwrap_or_default();
    let field = |key: &str| info.lines().find_map(|l| l.strip_prefix(key)).map(str::trim).filter(|v| !v.is_empty()).unwrap_or("unknown").to_string();
    (field("built "), field("commit "))
}
