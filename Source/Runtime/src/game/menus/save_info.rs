//! save_info.rs: the port's two files in each save the game writes to a slot (`SaveGame\N.sav`),
//! `N.sav.txt` and `N.wide.bmp`, so the launcher's Saves tab can show what the save itself
//! doesn't tell it.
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
//! the picture was taken, at the game's size (640×480, wider in widescreen), kept by a hook on
//! `capture_menu_thumbnail` before the original shrinks it; both pictures have the interface
//! the window draws over the screen painted in (ddraw.rs, `shown_picture`), but its letters. Both go
//! into the save's archive beside the game's files (`Files::store`, the crate `save_file`). The
//! game never reads either.

use bridge::menu::save_game;
use bridge::{Flow, GameStr};
use save_file::Part;

/// The screen as `capture_menu_thumbnail` last found it, and its width.
static SCREEN: std::sync::Mutex<Option<(Vec<u16>, usize)>> = std::sync::Mutex::new(None);

/// Hook on `capture_menu_thumbnail`: keeps the screen at its full size, then the original, with
/// the screen as shown in memory for it (`with_screen_shown`).
pub fn capture() -> Flow {
    *SCREEN.lock().unwrap() = crate::platform::ddraw::shown_picture();
    crate::platform::ddraw::with_screen_shown(bridge::menu::capture_menu_thumbnail::original);
    Flow::Done(())
}

/// Hook on `save_game`: the original, then the save's `.sav.txt` and `.wide.bmp`.
pub fn save(path: GameStr, name: GameStr) -> Flow {
    save_game::original(path, name);
    let windows_path = path.to_string_lossy();
    // Only the slots the load menu shows (not the battle autosave, battle.sav).
    let Some(slot) = windows_path.rsplit('\\').next().and_then(|f| f.strip_suffix(".sav")).filter(|n| n.parse::<u32>().is_ok()) else {
        return Flow::Done(());
    };
    let files = &crate::state().files;
    if files.save(slot).is_none() {
        eprintln!("gorky17: save info: no {windows_path} after saving");
        return Flow::Done(());
    }
    let date = crate::platform::clock::mac_local_time();
    let saved = format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", date.year, date.month, date.day, date.hour, date.minute, date.second);
    let (built, commit) = build();
    let text = format!("# Gorky 17 save information (the launcher's Saves tab shows it)\nsaved {saved}\nbuilt {built}\ncommit {commit}\nport-version {}\n", settings::VERSION);
    if let Err(e) = files.store(slot, Part::Info, text.into_bytes()) {
        eprintln!("gorky17: save info: cannot write save {slot}'s information: {e}");
    }
    if let Some((picture, width)) = SCREEN.lock().unwrap().as_ref() {
        if let Err(e) = files.store(slot, Part::Screen, crate::platform::mac::display::bmp_sized(picture, *width)) {
            eprintln!("gorky17: save info: cannot write save {slot}'s screen: {e}");
        }
    }
    Flow::Done(())
}

/// The program's build: when it was built and from which commit (`Build.txt` beside the program,
/// written by Build.sh; "unknown" when missing).
pub fn build() -> (String, String) {
    let info = std::env::current_exe().ok().and_then(|e| std::fs::read_to_string(e.with_file_name("Build.txt")).ok()).unwrap_or_default();
    let field = |key: &str| info.lines().find_map(|l| l.strip_prefix(key)).map(str::trim).filter(|v| !v.is_empty()).unwrap_or("unknown").to_string();
    (field("built "), field("commit "))
}
