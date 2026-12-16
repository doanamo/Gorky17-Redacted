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
//! `capture_menu_thumbnail`. With the interface on the GPU memory lacks the interface, so the
//! hook makes both pictures from the frame as the window shows it, drawn once offscreen
//! (ddraw.rs, `shown_picture`), and writes the 213×160 thumbnail itself, each of its pixels the
//! mean of 3×3 of the screen's middle 640 columns, where the game wraps it as its surface;
//! elsewhere (the Software Renderer, the original look) memory holds the whole interface and
//! the original shrinks it. Both go into the save's archive beside the game's files
//! (`Files::store`, the crate `save_file`). The game never reads either.

use bridge::canvas::surface_wrap;
use bridge::menu::{MENU_THUMBNAIL, MENU_THUMBNAIL_PIXELS, SCREEN_FORMAT, SLOT_THUMBNAIL, SLOT_THUMBNAIL_PIXELS, capture_menu_thumbnail, save_game};
use bridge::{Flow, GameStr};
use save_file::Part;

/// The screen as `capture_menu_thumbnail` last found it, and its width.
static SCREEN: std::sync::Mutex<Option<(Vec<u16>, usize)>> = std::sync::Mutex::new(None);

/// Hook on `capture_menu_thumbnail`: keeps the screen as shown at its full size and makes the
/// thumbnail from it (`thumbnail`), or with no GPU frame the original's from memory.
pub fn capture() -> Flow {
    let shown = crate::platform::ddraw::shown_picture();
    match shown.as_ref().filter(|_| crate::platform::ddraw::shown_on_gpu() && bridge::program::CURRENT_LEVEL.get().is_some()) {
        Some((picture, width)) => thumbnail(picture, *width),
        None => capture_menu_thumbnail::original(),
    }
    *SCREEN.lock().unwrap() = shown;
    Flow::Done(())
}

/// What the original does with a level loaded, from the frame as shown (`picture`, `width` ×
/// 480): its middle 640 columns shrunk to 213×160 into the thumbnail's pixels, each the mean of
/// 3×3, and the two thumbnail surfaces made over their pixels.
fn thumbnail(picture: &[u16], width: usize) {
    let x0 = width.saturating_sub(640) / 2;
    let mut bytes = Vec::with_capacity(213 * 160 * 2);
    for y in 0..160 {
        for x in 0..213 {
            let mut sum = [0u32; 3];
            for dy in 0..3 {
                for &p in &picture[(3 * y + dy) * width + x0 + 3 * x..][..3] {
                    let p = p as u32;
                    sum[0] += p >> 11;
                    sum[1] += (p >> 5) & 0x3f;
                    sum[2] += p & 0x1f;
                }
            }
            let [r, g, b] = sum.map(|v| (v + 4) / 9);
            bytes.extend_from_slice(&((r << 11 | g << 5 | b) as u16).to_le_bytes());
        }
    }
    if let Some(pixels) = bridge::windows::Buffer::at(MENU_THUMBNAIL_PIXELS, bytes.len() as u32) {
        pixels.with_mut(|p| p.copy_from_slice(&bytes));
    }
    surface_wrap(MENU_THUMBNAIL, MENU_THUMBNAIL_PIXELS, 213, 160, 426, SCREEN_FORMAT);
    surface_wrap(SLOT_THUMBNAIL, SLOT_THUMBNAIL_PIXELS, 213, 160, 426, SCREEN_FORMAT);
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
